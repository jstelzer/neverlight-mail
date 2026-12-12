//! OAuth redirect handling — local HTTP server for desktop/TUI clients.

use crate::callback::Redirect;
use crate::types::OAuthError;

/// Platform-specific OAuth redirect handling.
pub trait OAuthRedirectHandler: Send + Sync {
    /// The redirect URI to register with the OAuth server.
    fn redirect_uri(&self) -> String;

    /// Open the authorization URL in the system browser.
    fn open_browser(&self, url: &str) -> Result<(), OAuthError>;

    /// Wait for the redirect that carries `state`: a code or the server's
    /// error. Anything else that reaches the handler, including a callback
    /// with another state or none, is answered and ignored, so it can't end
    /// the sign-in. The caller still checks the result (`accept_redirect`).
    fn wait_for_redirect(
        &self,
        state: &str,
    ) -> impl std::future::Future<Output = Result<Redirect, OAuthError>> + Send;
}

/// Local HTTP server redirect handler for desktop and TUI clients.
///
/// Binds to `127.0.0.1:0` (OS-assigned port), serves the redirect callback,
/// and extracts the authorization response from the query string.
pub struct LocalServerRedirect {
    listener: tokio::net::TcpListener,
    port: u16,
    app_name: String,
}

impl LocalServerRedirect {
    /// Create a new redirect handler, binding to an OS-assigned port.
    ///
    /// `app_name` is shown in the browser success page (e.g. "Neverlight Mail").
    pub async fn bind(app_name: &str) -> Result<Self, OAuthError> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| OAuthError::Redirect(format!("Failed to bind redirect listener: {e}")))?;

        let port = listener
            .local_addr()
            .map_err(|e| OAuthError::Redirect(format!("Failed to get local addr: {e}")))?
            .port();

        log::info!("OAuth redirect listener bound to 127.0.0.1:{port}");
        Ok(Self {
            listener,
            port,
            app_name: app_name.to_string(),
        })
    }

    /// The browser page for the redirect this sign-in was waiting for.
    fn page(&self, redirect: &Redirect) -> String {
        let app = html_escape(&self.app_name);
        let body = match redirect {
            Redirect::Code { .. } => format!(
                "<h2>Authorization received</h2>\
                 <p>You can close this tab and return to {app}.</p>"
            ),
            Redirect::Error {
                error, description, ..
            } => format!(
                "<h2>Authorization failed</h2><p>{}: {}</p>\
                 <p>You can close this tab and return to {app}.</p>",
                html_escape(error),
                html_escape(description),
            ),
        };
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n\
             <!DOCTYPE html><html><body>{body}</body></html>"
        )
    }
}

impl OAuthRedirectHandler for LocalServerRedirect {
    fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}/callback", self.port)
    }

    fn open_browser(&self, url: &str) -> Result<(), OAuthError> {
        open::that(url).map_err(|e| OAuthError::Redirect(format!("Failed to open browser: {e}")))
    }

    async fn wait_for_redirect(&self, state: &str) -> Result<Redirect, OAuthError> {
        let timeout = std::time::Duration::from_secs(120);

        tokio::time::timeout(timeout, async {
            loop {
                let (mut stream, addr) = self
                    .listener
                    .accept()
                    .await
                    .map_err(|e| OAuthError::Redirect(format!("Accept failed: {e}")))?;

                log::debug!("OAuth redirect: accepted connection from {addr}");

                let mut buf = vec![0u8; 4096];
                let n = tokio::io::AsyncReadExt::read(&mut stream, &mut buf)
                    .await
                    .map_err(|e| OAuthError::Redirect(format!("Read failed: {e}")))?;

                if n == 0 {
                    log::debug!("OAuth redirect: empty request, waiting for next connection");
                    continue;
                }

                let request = String::from_utf8_lossy(&buf[..n]);
                // The path only: the query is the authorization code.
                let first_line = request.lines().next().unwrap_or("");
                let path = first_line.split(['?', ' ']).nth(1).unwrap_or("");
                log::debug!("OAuth redirect: request for {path}");

                // Skip non-callback requests (favicon.ico, preflight, etc.)
                // and callbacks for another sign-in.
                let (response, outcome) = match parse_callback_request(&request) {
                    Some(redirect) if redirect.state() == Some(state) => {
                        log::info!("OAuth redirect: received the authorization response");
                        (self.page(&redirect), Some(redirect))
                    }
                    Some(_) => {
                        log::warn!("OAuth redirect: ignoring a callback for another sign-in");
                        (BAD_REQUEST.to_string(), None)
                    }
                    None => {
                        log::debug!("OAuth redirect: non-callback request, waiting for next");
                        (NOT_FOUND.to_string(), None)
                    }
                };
                let _ = tokio::io::AsyncWriteExt::write_all(&mut stream, response.as_bytes()).await;
                let _ = tokio::io::AsyncWriteExt::shutdown(&mut stream).await;

                if let Some(redirect) = outcome {
                    return Ok(redirect);
                }
            }
        })
        .await
        .map_err(|_| {
            OAuthError::Redirect("Timed out waiting for browser authorization (120s)".into())
        })?
    }
}

const BAD_REQUEST: &str = "HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n";
const NOT_FOUND: &str = "HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n";

/// The authorization response in an HTTP request to `/callback`; `None` for
/// any other request.
fn parse_callback_request(request: &str) -> Option<Redirect> {
    // "GET /callback?code=abc&state=xyz HTTP/1.1"
    let path = request.lines().next()?.split_whitespace().nth(1)?;
    let (path_part, query) = path.split_once('?')?;
    if path_part != "/callback" {
        return None;
    }
    Redirect::from_query(query)
}

/// Escape HTML special characters for safe interpolation into HTML content.
fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_callback_request() {
        let request = "GET /callback?code=abc123&state=xyz789&iss=https%3A%2F%2Fexample.com HTTP/1.1\r\nHost: 127.0.0.1:49152\r\n";
        assert_eq!(
            parse_callback_request(request),
            Some(Redirect::Code {
                code: "abc123".into(),
                state: Some("xyz789".into()),
                iss: Some("https://example.com".into()),
            })
        );
    }

    #[test]
    fn parses_an_error_callback_request() {
        let request = "GET /callback?error=access_denied&state=xyz HTTP/1.1\r\n";
        let Some(Redirect::Error { error, state, .. }) = parse_callback_request(request) else {
            panic!("expected an error redirect");
        };
        assert_eq!(
            (error.as_str(), state.as_deref()),
            ("access_denied", Some("xyz"))
        );
    }

    #[test]
    fn other_requests_are_not_the_callback() {
        for request in [
            "GET /callback?state=xyz HTTP/1.1\r\n",
            "GET /callback HTTP/1.1\r\n",
            "GET /other?code=abc&state=xyz HTTP/1.1\r\n",
            "GET /favicon.ico HTTP/1.1\r\n",
            "",
        ] {
            assert_eq!(parse_callback_request(request), None, "{request:?}");
        }
    }

    #[test]
    fn html_escape_prevents_injection() {
        assert_eq!(html_escape("<script>"), "&lt;script&gt;");
        assert_eq!(html_escape("A & B"), "A &amp; B");
    }

    #[tokio::test]
    async fn a_callback_for_another_sign_in_doesnt_end_the_wait() {
        let redirect = LocalServerRedirect::bind("test").await.unwrap();
        let uri = redirect.redirect_uri();
        let deliver = tokio::spawn(async move {
            let http = crate::http_client_builder().build().unwrap();
            let mut statuses = Vec::new();
            for query in [
                "error=access_denied&state=forged",
                "error=access_denied",
                "code=abc&state=mine",
            ] {
                let status = http
                    .get(format!("{uri}?{query}"))
                    .send()
                    .await
                    .unwrap()
                    .status();
                statuses.push(status.as_u16());
            }
            statuses
        });
        let got = redirect.wait_for_redirect("mine").await.unwrap();
        assert_eq!(got.state(), Some("mine"));
        assert_eq!(deliver.await.unwrap(), [400, 400, 200]);
    }
}
