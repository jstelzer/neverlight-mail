//! JMAP HTTP transport layer.
//!
//! Handles batched method calls and error classification; blobs are `blob.rs`.
//! All JMAP operations go through `JmapClient`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Arc, PoisonError};
use std::time::Duration;
use tokio::sync::{Mutex, RwLock};

/// Capabilities URN constants.
pub(crate) const CAP_CORE: &str = "urn:ietf:params:jmap:core";
pub(crate) const CAP_MAIL: &str = "urn:ietf:params:jmap:mail";
pub(crate) const CAP_SUBMISSION: &str = "urn:ietf:params:jmap:submission";

/// A JMAP API request (RFC 8620 §3.3).
#[derive(Debug, Serialize)]
pub(crate) struct JmapRequest {
    pub using: Vec<String>,
    #[serde(rename = "methodCalls")]
    pub method_calls: Vec<MethodCall>,
}

/// A single method call within a JMAP request.
/// `[method_name, arguments, call_id]`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MethodCall(pub String, pub Value, pub String);

/// A JMAP API response (RFC 8620 §3.4).
#[derive(Debug, Deserialize)]
pub struct JmapResponse {
    #[serde(rename = "methodResponses")]
    pub method_responses: Vec<MethodCall>,
    #[serde(rename = "sessionState")]
    pub session_state: Option<String>,
}

use crate::engine::capabilities::CapabilityAccounts;
use crate::engine::drafts::AttachmentLimits;
pub(crate) use crate::engine::error::JmapError;
use crate::engine::error::MethodErrorKind;
use crate::engine::limits::{Gates, ServerLimits};
use crate::engine::session::JmapSession;

/// JMAP HTTP client. Holds the session's URLs and sends batched requests.
///
/// Auth is stored in a swappable `Arc<RwLock<String>>` and applied per-request,
/// allowing transparent token refresh for OAuth accounts.
///
/// The session's URLs and capabilities are swappable the same way: every
/// response carries `sessionState`, and when it changes the client fetches
/// the session again (RFC 8620 §3.4) and every clone uses the new values.
/// `account_id` stays fixed: it is the account the cache holds. If the
/// server drops it, calls fail with `accountNotFound`, which says reconnect.
#[derive(Debug, Clone)]
pub struct JmapClient {
    /// API calls, under `API_TIMEOUT`.
    pub(crate) http: reqwest::Client,
    /// The push stream and blob transfers: a connect timeout and TCP
    /// keepalive, no total timeout (#100). Push watches for its pings itself.
    pub(crate) stream_http: reqwest::Client,
    auth: Arc<RwLock<String>>,
    pub(crate) session_url: Arc<str>,
    endpoints: Arc<std::sync::RwLock<Endpoints>>,
    /// Held while fetching a changed session, so calls that see the same
    /// change together fetch it once.
    refreshing: Arc<Mutex<()>>,
    /// The name the account signed in with (a token's username; none for
    /// OAuth). Cyrus reports `alice` as the session's username for a login
    /// of `alice@domain`, so this can be the address the session's isn't.
    login: Option<Arc<str>>,
    /// For OAuth: how the access token is renewed before it expires.
    renewal: Option<Arc<Renewal>>,
    pub account_id: String,
}

/// What the client uses from the Session object (RFC 8620 §2).
#[derive(Debug, Clone)]
pub(crate) struct Endpoints {
    /// The last `sessionState` acted on. It starts as the session's `state`;
    /// after a refetch it is the value the responses reported, so a server
    /// whose Session object and responses disagree costs one fetch per
    /// change, not one per call.
    state: String,
    api_url: String,
    pub(crate) upload_url: String,
    pub(crate) download_url: String,
    /// Who the server says is signed in (RFC 8620 §2 `username`).
    username: String,
    event_source_url: Option<String>,
    /// The accounts holding the vacation response and Masked Email.
    capability_accounts: CapabilityAccounts,
    using: Vec<String>,
    attachment_limits: AttachmentLimits,
    limits: ServerLimits,
    pub(crate) gates: Gates,
}

impl Endpoints {
    fn new(session: &JmapSession, state: String) -> Self {
        let limits = ServerLimits::from_session(session);
        Endpoints {
            gates: Gates::new(&limits),
            limits,
            state,
            api_url: session.api_url.clone(),
            upload_url: session.upload_url.clone(),
            download_url: session.download_url.clone(),
            username: session.username.clone(),
            event_source_url: session.event_source_url.clone(),
            capability_accounts: session.capability_accounts.clone(),
            using: using_capabilities(session.supports_submission),
            attachment_limits: AttachmentLimits::from_session(session),
        }
    }
}

/// The longest one API call may take, connecting through reading the whole
/// response. Tests use a short one, so a test can show a push stream
/// outliving it.
#[cfg(not(test))]
const API_TIMEOUT: Duration = Duration::from_secs(60);
#[cfg(test)]
pub(crate) const API_TIMEOUT: Duration = Duration::from_secs(3);

/// Connecting, for the push stream and blob transfers, which have no total
/// timeout: they take as long as they take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// TCP keepalive on long connections, so the OS notices a peer that's gone
/// (sleep and wake, a network change) on a transfer with nothing to read.
const TCP_KEEPALIVE: Duration = Duration::from_secs(30);

mod baseline;
pub(crate) mod renewal;
mod resend;
pub(crate) use renewal::Renewal;
use resend::Resend;

impl JmapClient {
    /// A client for `session`, fetched from `session_url` with `auth_header`.
    pub fn new(
        session_url: String,
        session: &JmapSession,
        auth_header: String,
    ) -> Result<Self, JmapError> {
        // Validate the auth header value is usable
        reqwest::header::HeaderValue::from_str(&auth_header)
            .map_err(|e| JmapError::Protocol(format!("invalid auth header: {e}")))?;

        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            reqwest::header::CONTENT_TYPE,
            reqwest::header::HeaderValue::from_static("application/json"),
        );

        let http = neverlight_mail_oauth::http_client_builder()
            .default_headers(headers)
            .timeout(API_TIMEOUT)
            .build()?;
        let stream_http = neverlight_mail_oauth::http_client_builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .tcp_keepalive(TCP_KEEPALIVE)
            .build()?;

        Ok(JmapClient {
            http,
            stream_http,
            auth: Arc::new(RwLock::new(auth_header)),
            session_url: session_url.into(),
            endpoints: Arc::new(std::sync::RwLock::new(Endpoints::new(
                session,
                session.state.clone(),
            ))),
            refreshing: Arc::new(Mutex::new(())),
            login: None,
            renewal: None,
            account_id: session.account_id.clone(),
        })
    }

    /// The session's EventSource URL template, if the server offers push.
    pub fn event_source_url(&self) -> Option<String> {
        self.endpoints().event_source_url
    }

    /// Who is signed in: the session's `username`, then the name the
    /// account signed in with. Either may be the account's address, the
    /// sender of last resort (`submit::resolve_sender`, #128).
    pub fn signed_in_as(&self) -> Vec<String> {
        let mut names = vec![self.endpoints().username];
        names.extend(self.login.as_deref().map(str::to_string));
        names
    }

    /// Record the name the account signed in with.
    pub(crate) fn with_login(mut self, login: &str) -> Self {
        self.login = Some(login.into());
        self
    }

    /// The accounts holding the vacation response and Masked Email, as of
    /// the session the client last fetched; `None` where not offered.
    pub(crate) fn capability_accounts(&self) -> CapabilityAccounts {
        self.endpoints().capability_accounts
    }

    /// The server's attachment limits, as of the session the client last
    /// fetched.
    pub fn attachment_limits(&self) -> AttachmentLimits {
        self.endpoints().attachment_limits
    }

    /// The server's request limits, as of the session the client last
    /// fetched (#98).
    pub fn limits(&self) -> ServerLimits {
        self.endpoints().limits
    }

    pub(crate) fn endpoints(&self) -> Endpoints {
        self.endpoints
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Execute a batch of JMAP method calls in a single HTTP POST.
    ///
    /// Retries on 429, 503 and transient transport errors, at most 3 times:
    /// after `Retry-After` seconds (up to 60), else backing off 1, 2, 4 s.
    /// A request that changes something is sent again after a transport
    /// error only if it never reached the server, and after a 503 not at
    /// all ([`Resend`]).
    ///
    /// A changed `sessionState` fetches the session again (`note_session_state`).
    ///
    /// A request over `maxCallsInRequest` or `maxSizeRequest` fails before
    /// it's sent; at most `maxConcurrentRequests` are in flight per client
    /// (#98).
    pub async fn call(&self, method_calls: Vec<MethodCall>) -> Result<JmapResponse, JmapError> {
        self.call_with(&[], method_calls).await
    }

    /// [`Self::call`], also using `capabilities` (e.g. a sharing extension).
    pub async fn call_with(
        &self,
        capabilities: &[&str],
        method_calls: Vec<MethodCall>,
    ) -> Result<JmapResponse, JmapError> {
        let mut endpoints = self.endpoints();
        endpoints
            .using
            .extend(capabilities.iter().map(ToString::to_string));
        let limits = endpoints.limits;
        if method_calls.len() > limits.max_calls_in_request {
            return Err(JmapError::over_limit(
                "maxCallsInRequest",
                format!(
                    "{} method calls; the server takes up to {}",
                    method_calls.len(),
                    limits.max_calls_in_request
                ),
            ));
        }
        let resend = Resend::of(&method_calls);
        let body = serde_json::to_vec(&JmapRequest {
            using: endpoints.using,
            method_calls,
        })?;
        if let Some(max) = limits.max_size_request
            && body.len() as u64 > max
        {
            return Err(JmapError::over_limit(
                "maxSizeRequest",
                format!("{} bytes; the server takes up to {max}", body.len()),
            ));
        }

        let mut delay = Duration::from_secs(1);
        let max_retries = 3u32;
        let mut attempt = 0u32;

        loop {
            let _in_flight = endpoints
                .gates
                .requests
                .acquire()
                .await
                .map_err(|_| JmapError::Protocol("request gate closed".into()))?;
            let auth = self.auth_header().await;
            let sent = self
                .http
                .post(&endpoints.api_url)
                .header(reqwest::header::AUTHORIZATION, &auth)
                .body(body.clone())
                .send()
                .await;
            let resp = match sent {
                Ok(resp) => resp,
                Err(e) if attempt < max_retries && resend.allows(&e) => {
                    log::warn!(
                        "JMAP transport error — retry {}/{} in {:?}: {}",
                        attempt + 1,
                        max_retries,
                        delay,
                        e
                    );
                    tokio::time::sleep(delay).await;
                    delay *= 2;
                    attempt += 1;
                    continue;
                }
                Err(e) => return Err(e.into()),
            };

            let status = resp.status();
            if !status.is_success() {
                let retry_after = retry_after(&resp);
                let busy = resend.after_status(status);
                let failed = JmapError::from_failed_call(status, retry_after, &resp.bytes().await?);
                if (busy || failed.is_concurrency_limit()) && attempt < max_retries {
                    let wait = retry_after.unwrap_or(delay);
                    log::warn!(
                        "JMAP {failed} — retry {}/{} in {:?}",
                        attempt + 1,
                        max_retries,
                        wait
                    );
                    drop(_in_flight);
                    tokio::time::sleep(wait).await;
                    delay *= 2;
                    attempt += 1;
                    continue;
                }
                return Err(failed);
            }

            let jmap_resp: JmapResponse = read_json(resp).await?;
            self.note_session_state(jmap_resp.session_state.as_deref())
                .await;

            // A method-level error fails the whole call.
            if let Some(mc) = jmap_resp.method_responses.iter().find(|mc| mc.0 == "error") {
                let field = |name: &str| mc.1.get(name).and_then(|v| v.as_str()).unwrap_or("");
                return Err(JmapError::Method {
                    method: mc.2.clone(),
                    kind: MethodErrorKind::from_type(field("type")),
                    description: field("description").to_string(),
                });
            }

            return Ok(jmap_resp);
        }
    }

    /// Fetch the session again if `reported` (a response's `sessionState`)
    /// isn't the state the client last acted on, and use its URLs and
    /// capabilities from now on. A failed fetch keeps the old ones: requests
    /// to a URL that moved fail into the caller's reconnect path, and the
    /// client doesn't try again until the state changes again.
    async fn note_session_state(&self, reported: Option<&str>) {
        let Some(reported) = reported else {
            return;
        };
        if self.endpoints().state == reported {
            return;
        }
        let _refreshing = self.refreshing.lock().await;
        let old = self.endpoints().state;
        if old == reported {
            return; // another call fetched it while this one waited
        }
        let fresh = match self.fetch_session().await {
            Ok(session) => {
                if session.account_id != self.account_id {
                    log::warn!(
                        "JMAP session changed and its mail account is now {}; \
                         this client stays on {} until it reconnects",
                        session.account_id,
                        self.account_id
                    );
                }
                log::info!("JMAP session state {old} -> {reported}: fetched the session again");
                let fresh = Endpoints::new(&session, reported.to_owned());
                Endpoints {
                    gates: self.endpoints().gates.carry(&fresh.limits),
                    ..fresh
                }
            }
            Err(e) => {
                log::warn!(
                    "JMAP session state {old} -> {reported}, but fetching the session failed \
                     ({e}); keeping the old one"
                );
                Endpoints {
                    state: reported.to_owned(),
                    ..self.endpoints()
                }
            }
        };
        *self
            .endpoints
            .write()
            .unwrap_or_else(PoisonError::into_inner) = fresh;
    }

    /// GET the Session resource (RFC 8620 §2) with the client's auth.
    async fn fetch_session(&self) -> Result<JmapSession, JmapError> {
        let auth = self.auth_header().await;
        let resp = self
            .http
            .get(self.session_url.as_ref())
            .header(reqwest::header::AUTHORIZATION, &auth)
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(JmapError::from_status(resp.status(), retry_after(&resp)));
        }
        let body: Value = read_json(resp).await?;
        let session = JmapSession::parse(&body).map_err(JmapError::Protocol)?;
        session
            .check_endpoints(&self.session_url)
            .map_err(JmapError::Protocol)?;
        Ok(session)
    }

    /// Build a method call with the client's account ID pre-filled.
    pub fn method(&self, name: &str, mut args: Value, call_id: &str) -> MethodCall {
        if let Some(obj) = args.as_object_mut() {
            obj.insert(
                "accountId".to_string(),
                Value::String(self.account_id.clone()),
            );
        }
        MethodCall(name.to_string(), args, call_id.to_string())
    }

    /// Build a back-reference (RFC 8620 §3.7) for use in batched requests.
    pub fn result_ref(result_of: &str, name: &str, path: &str) -> Value {
        serde_json::json!({
            "resultOf": result_of,
            "name": name,
            "path": path,
        })
    }
}

/// A response's body as `T`. A body that isn't JSON at all is `NotJson`
/// (worth trying again); JSON of the wrong shape is `Json` (it isn't).
pub(crate) async fn read_json<T: serde::de::DeserializeOwned>(
    resp: reqwest::Response,
) -> Result<T, JmapError> {
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("no content type")
        .to_owned();
    let bytes = resp.bytes().await?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| JmapError::NotJson {
        content_type,
        bytes: bytes.len(),
    })?;
    Ok(serde_json::from_value(value)?)
}

/// `Retry-After` in seconds (RFC 9110 §10.2.3), capped at a minute. The
/// HTTP-date form is ignored: the caller's own backoff applies.
pub(crate) fn retry_after(resp: &reqwest::Response) -> Option<Duration> {
    let secs: u64 = resp
        .headers()
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()?;
    Some(Duration::from_secs(secs.min(60)))
}

fn using_capabilities(supports_submission: bool) -> Vec<String> {
    let mut using = vec![CAP_CORE.to_string(), CAP_MAIL.to_string()];
    if supports_submission {
        using.push(CAP_SUBMISSION.to_string());
    }
    using
}

#[cfg(test)]
#[path = "client_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "client_failure_tests.rs"]
mod failure_tests;

#[cfg(test)]
#[path = "client_redirect_tests.rs"]
mod redirect_tests;
