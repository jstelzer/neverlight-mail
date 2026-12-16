//! Fastmail's Masked Email (#177): an address per site, made by a password
//! manager at sign-up. The account's list is fetched whole (there's no
//! `/changes`) and cached per account; a message to one of them says which
//! site it's for, and the address can be disabled (its mail goes to Trash)
//! or deleted (its mail bounces) from there.
//!
//! A session offers it when an account lists the capability
//! (`CapabilityAccounts`): a browser sign-in that asked for its scope (#176),
//! or an API token made with it. Nothing is sent otherwise.

use jiff::Timestamp;
use serde_json::{Value, json};

use crate::engine::address::parse_unfinished_address_list;
use crate::engine::client::{JmapClient, MethodCall};
use crate::engine::config::AuthMethod;
use crate::engine::error::{JmapError, check_set};

pub(crate) const CAP_MASKED_EMAIL: &str = "https://www.fastmail.com/dev/maskedemail";

/// What happens to mail sent to a masked address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaskedState {
    /// New, and no mail yet: deleted after 24 hours unless some arrives.
    Pending,
    /// Mail arrives as usual.
    Enabled,
    /// Mail goes straight to Trash.
    Disabled,
    /// Mail bounces.
    Deleted,
}

impl MaskedState {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            MaskedState::Pending => "pending",
            MaskedState::Enabled => "enabled",
            MaskedState::Disabled => "disabled",
            MaskedState::Deleted => "deleted",
        }
    }

    pub(crate) fn parse(s: &str) -> Option<Self> {
        match s {
            "pending" => Some(MaskedState::Pending),
            "enabled" => Some(MaskedState::Enabled),
            "disabled" => Some(MaskedState::Disabled),
            "deleted" => Some(MaskedState::Deleted),
            _ => None,
        }
    }
}

/// One masked address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaskedEmail {
    pub id: String,
    pub email: String,
    pub state: MaskedState,
    /// The site's origin (`https://example.com`), if one was given.
    pub for_domain: Option<String>,
    /// What it's for, in the user's words; may be empty.
    pub description: String,
    /// What made it (a password manager, the Fastmail app).
    pub created_by: String,
    pub created_at: Option<Timestamp>,
    pub last_message_at: Option<Timestamp>,
}

impl MaskedEmail {
    /// What to call it: the site, else the description; `None` with neither.
    pub fn site(&self) -> Option<&str> {
        name(self.for_domain.as_deref(), &self.description)
    }
}

fn name<'a>(for_domain: Option<&'a str>, description: &'a str) -> Option<&'a str> {
    for_domain
        .map(site_of)
        .or(Some(description.trim()))
        .filter(|s| !s.is_empty())
}

/// The site as a form shows it to edit: `example.com`, or the whole origin
/// when it isn't `https://`, so saving it unchanged keeps it.
fn typed_site(for_domain: Option<&str>) -> String {
    let Some(origin) = for_domain else {
        return String::new();
    };
    match origin.strip_prefix("https://") {
        Some(host) => host.trim_end_matches('/').to_owned(),
        None => origin.to_owned(),
    }
}

/// `https://example.com` → `example.com`: what the user knows the site as.
fn site_of(origin: &str) -> &str {
    let host = origin.split_once("://").map_or(origin, |(_, rest)| rest);
    host.trim_end_matches('/')
}

/// Whether an account can use Masked Email.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaskedEmailAccess {
    Offered,
    /// Not offered, and the account signed in with a browser before sign-ins
    /// asked for its scope (#176): a new sign-in may get it. Offered quietly,
    /// where Masked Email would show.
    SignInAgain,
    /// Its server, or its credential, doesn't offer it.
    NotOffered,
}

/// Whether an account signed in with `auth`, connected as `client`, has
/// Masked Email.
pub fn access(auth: &AuthMethod, client: &JmapClient) -> MaskedEmailAccess {
    if client.capability_accounts().masked_email.is_some() {
        return MaskedEmailAccess::Offered;
    }
    match auth {
        AuthMethod::OAuth { scope: None, .. } => MaskedEmailAccess::SignInAgain,
        _ => MaskedEmailAccess::NotOffered,
    }
}

#[derive(Debug, thiserror::Error)]
pub enum MaskedEmailError {
    #[error("This account doesn't offer Masked Email")]
    NotOffered,
    #[error(transparent)]
    Server(#[from] JmapError),
}

/// The account's masked addresses; `None` if it doesn't offer Masked
/// Email (nothing is sent then).
pub async fn list(client: &JmapClient) -> Result<Option<Vec<MaskedEmail>>, JmapError> {
    let Some(account) = client.capability_accounts().masked_email else {
        return Ok(None);
    };
    let call = MethodCall(
        "MaskedEmail/get".into(),
        json!({ "accountId": account, "ids": null }),
        "m0".into(),
    );
    let resp = client.call_with(&[CAP_MASKED_EMAIL], vec![call]).await?;
    let list = resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "m0")
        .and_then(|mc| mc.1.get("list"))
        .and_then(Value::as_array)
        .ok_or_else(|| JmapError::Protocol("MaskedEmail/get returned no list".into()))?;
    list.iter().map(parse).collect::<Result<_, _>>().map(Some)
}

/// Set a masked address's state: `Disabled` sends its mail to Trash,
/// `Deleted` bounces it, `Enabled` lets it through again.
pub async fn set_state(
    client: &JmapClient,
    id: &str,
    state: MaskedState,
) -> Result<(), MaskedEmailError> {
    let account = client
        .capability_accounts()
        .masked_email
        .ok_or(MaskedEmailError::NotOffered)?;
    let call = MethodCall(
        "MaskedEmail/set".into(),
        json!({ "accountId": account, "update": { id: { "state": state.as_str() } } }),
        "m0".into(),
    );
    answer(client, call).await?;
    Ok(())
}

/// A masked address to make.
#[derive(Debug, Clone)]
pub struct NewMaskedEmail {
    /// The site's origin (`https://example.com`).
    pub for_domain: String,
    pub description: String,
    /// `Pending` (deleted in a day unless mail arrives) or `Enabled`.
    pub state: MaskedState,
}

/// Why a new address can't be made from what was typed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BadSite {
    #[error("Give the site it's for, or a note")]
    Empty,
    #[error("{0:?} isn't a site (example.com)")]
    NotASite(String),
}

impl NewMaskedEmail {
    /// A new address, enabled at once, for `site` and `note` as a person
    /// types them (`Purpose::typed`).
    pub fn for_site(site: &str, note: &str) -> Result<Self, BadSite> {
        let purpose = Purpose::typed(site, note)?;
        Ok(NewMaskedEmail {
            for_domain: purpose.for_domain.unwrap_or_default(),
            description: purpose.description,
            state: MaskedState::Enabled,
        })
    }
}

/// What a masked address is for (#250): its site, its note, or both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Purpose {
    /// The site's origin (`https://example.com`).
    pub for_domain: Option<String>,
    pub description: String,
}

impl Purpose {
    /// What an address for this is called (`MaskedEmail::site`).
    pub fn site(&self) -> Option<&str> {
        name(self.for_domain.as_deref(), &self.description)
    }

    /// The site as a form shows it to edit (`MaskedEmail::typed_site`).
    pub fn typed_site(&self) -> String {
        typed_site(self.for_domain.as_deref())
    }

    /// `site` as a person types it (`example.com`, or a URL: only its
    /// origin is kept, as Fastmail stores it) and `note`. Either may be
    /// blank, not both.
    pub fn typed(site: &str, note: &str) -> Result<Self, BadSite> {
        let (site, note) = (site.trim(), note.trim());
        if site.is_empty() && note.is_empty() {
            return Err(BadSite::Empty);
        }
        let for_domain = match site.is_empty() {
            true => None,
            false => Some(origin(site).ok_or_else(|| BadSite::NotASite(site.to_owned()))?),
        };
        Ok(Purpose {
            for_domain,
            description: note.to_owned(),
        })
    }
}

impl MaskedEmail {
    /// The site as a form shows it to edit (`typed_site`).
    pub fn typed_site(&self) -> String {
        typed_site(self.for_domain.as_deref())
    }

    /// This address with `purpose`, as the server keeps it after `edit`.
    pub fn with_purpose(&self, purpose: &Purpose) -> MaskedEmail {
        MaskedEmail {
            for_domain: purpose.for_domain.clone(),
            description: purpose.description.clone(),
            ..self.clone()
        }
    }
}

/// Change what a masked address is for (#250). A site left blank clears
/// the address's `forDomain`, as a new one without a site has none.
pub async fn edit(
    client: &JmapClient,
    id: &str,
    purpose: &Purpose,
) -> Result<(), MaskedEmailError> {
    let account = client
        .capability_accounts()
        .masked_email
        .ok_or(MaskedEmailError::NotOffered)?;
    let change = json!({
        "forDomain": purpose.for_domain.as_deref().unwrap_or_default(),
        "description": purpose.description,
    });
    let call = MethodCall(
        "MaskedEmail/set".into(),
        json!({ "accountId": account, "update": { id: change } }),
        "m0".into(),
    );
    answer(client, call).await?;
    Ok(())
}

/// `example.com`, `https://Example.com/sign-up?x=1` → `https://example.com`.
/// An `http://` site keeps its scheme; anything else that isn't a host name
/// (no dot, a space, credentials) is `None`.
fn origin(site: &str) -> Option<String> {
    let (scheme, rest) = match site.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => ("http", rest),
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => ("https", rest),
        Some(_) => return None,
        None => ("https", site),
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let name = host.rsplit_once(':').map_or(host, |(name, port)| {
        match !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) {
            true => name,
            false => host,
        }
    });
    let label_ok = |l: &str| {
        !l.is_empty()
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars().all(|c| c.is_alphanumeric() || c == '-')
    };
    let ok = name.contains('.') && name.split('.').all(label_ok);
    ok.then(|| format!("{scheme}://{}", host.to_lowercase()))
}

/// Make a masked address; what came back, with the server's id and address.
pub async fn create(
    client: &JmapClient,
    new: &NewMaskedEmail,
) -> Result<MaskedEmail, MaskedEmailError> {
    let account = client
        .capability_accounts()
        .masked_email
        .ok_or(MaskedEmailError::NotOffered)?;
    let mut sent = json!({
        "state": new.state.as_str(),
        "description": new.description,
    });
    // A note alone: no site, so no forDomain.
    if !new.for_domain.is_empty() {
        sent["forDomain"] = json!(new.for_domain);
    }
    let call = MethodCall(
        "MaskedEmail/set".into(),
        json!({ "accountId": account, "create": { "new": sent } }),
        "m0".into(),
    );
    let answer = answer(client, call).await?;
    let created = answer
        .pointer("/created/new")
        .and_then(Value::as_object)
        .ok_or_else(|| JmapError::Protocol("MaskedEmail/set created nothing".into()))?;
    // What was sent, with what the server set.
    let mut whole = sent.as_object().cloned().unwrap_or_default();
    whole.extend(created.clone());
    Ok(parse(&Value::Object(whole))?)
}

async fn answer(client: &JmapClient, call: MethodCall) -> Result<Value, JmapError> {
    let resp = client.call_with(&[CAP_MASKED_EMAIL], vec![call]).await?;
    let answer = resp
        .method_responses
        .into_iter()
        .find(|mc| mc.2 == "m0")
        .ok_or_else(|| JmapError::Protocol("No MaskedEmail/set response".into()))?;
    check_set(&answer.1, "MaskedEmail/set")?;
    Ok(answer.1)
}

fn parse(item: &Value) -> Result<MaskedEmail, JmapError> {
    let text = |name: &str| item.get(name).and_then(Value::as_str);
    let required = |name: &str| {
        text(name)
            .map(str::to_owned)
            .ok_or_else(|| JmapError::Protocol(format!("A masked address without {name}")))
    };
    let date = |name: &str| text(name).and_then(|s| s.parse::<Timestamp>().ok());
    let state = text("state").unwrap_or("enabled");
    Ok(MaskedEmail {
        id: required("id")?,
        email: required("email")?,
        state: MaskedState::parse(state)
            .ok_or_else(|| JmapError::Protocol(format!("A masked address in state {state:?}")))?,
        for_domain: text("forDomain")
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        description: text("description").unwrap_or_default().to_owned(),
        created_by: text("createdBy").unwrap_or_default().to_owned(),
        created_at: date("createdAt"),
        last_message_at: date("lastMessageAt"),
    })
}

/// The masked address a message was sent to, if one of its recipients
/// (`to` and `cc`, as `MessageSummary` holds them) is one of `masked`.
pub fn sent_to<'a>(masked: &'a [MaskedEmail], to: &str, cc: &str) -> Option<&'a MaskedEmail> {
    recipients(to, cc)
        .into_iter()
        .find_map(|r| masked.iter().find(|m| m.email.eq_ignore_ascii_case(&r)))
}

/// A message's recipients' addresses (`to`, then `cc`, as `MessageSummary`
/// holds them), in order: what `sent_to` compares, ignoring ASCII case, for
/// an app that holds its list elsewhere (the macOS app's, across the FFI).
pub fn recipients(to: &str, cc: &str) -> Vec<String> {
    parse_unfinished_address_list(to)
        .into_iter()
        .chain(parse_unfinished_address_list(cc))
        .map(|r| r.email)
        .collect()
}

#[cfg(test)]
#[path = "masked_email_tests.rs"]
mod tests;
