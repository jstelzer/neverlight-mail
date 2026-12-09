//! The authorization response (RFC 6749 §4.1.2): what the server sends the
//! browser back to the redirect URI with, and the checks before its code is
//! used. Shared by the loopback listener (COSMIC, TUI) and the macOS/iOS app,
//! which gets the callback URL from the system and hands it over via FFI.

use crate::types::{OAuthError, OAuthMetadata};

/// An authorization response, parsed from the redirect's query string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Redirect {
    /// The user approved: a code to exchange.
    Code {
        code: String,
        state: Option<String>,
        iss: Option<String>,
    },
    /// The server refused (RFC 6749 §4.1.2.1), e.g. `access_denied` or
    /// `invalid_target`.
    Error {
        error: String,
        description: String,
        state: Option<String>,
        iss: Option<String>,
    },
}

impl Redirect {
    /// Parse a query string (without the `?`). `None` if it carries neither
    /// a code nor an error.
    pub fn from_query(query: &str) -> Option<Self> {
        let mut code = None;
        let mut error = None;
        let mut description = None;
        let mut state = None;
        let mut iss = None;
        for pair in query.split('&') {
            let Some((key, value)) = pair.split_once('=') else {
                continue;
            };
            let slot = match key {
                "code" => &mut code,
                "error" => &mut error,
                "error_description" => &mut description,
                "state" => &mut state,
                "iss" => &mut iss,
                _ => continue,
            };
            *slot = Some(url_decode(value));
        }
        match (error, code) {
            (Some(error), _) => Some(Self::Error {
                error,
                description: description.unwrap_or_default(),
                state,
                iss,
            }),
            (None, Some(code)) => Some(Self::Code { code, state, iss }),
            (None, None) => None,
        }
    }

    /// Parse a full redirect URL, such as the one `ASWebAuthenticationSession`
    /// returns.
    pub fn from_url(url: &str) -> Option<Self> {
        let (_, rest) = url.split_once('?')?;
        let query = rest.split('#').next().unwrap_or(rest);
        Self::from_query(query)
    }

    /// The `state` it carries, if any.
    pub fn state(&self) -> Option<&str> {
        match self {
            Self::Code { state, .. } | Self::Error { state, .. } => state.as_deref(),
        }
    }

    fn iss(&self) -> Option<&str> {
        match self {
            Self::Code { iss, .. } | Self::Error { iss, .. } => iss.as_deref(),
        }
    }
}

/// Whether the server says it puts `iss` on its redirects (RFC 9207).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssuerParameter {
    /// Advertised: a redirect without `iss` is refused.
    Sent,
    /// Not advertised: `iss` is checked only when present.
    NotAdvertised,
}

impl IssuerParameter {
    /// From the server's metadata
    /// (`authorization_response_iss_parameter_supported`).
    pub fn of(metadata: &OAuthMetadata) -> Self {
        if metadata.authorization_response_iss_parameter_supported {
            Self::Sent
        } else {
            Self::NotAdvertised
        }
    }
}

/// What one sign-in expects of its redirect.
#[derive(Debug, Clone, Copy)]
pub struct ExpectedRedirect<'a> {
    pub state: &'a str,
    pub issuer: &'a str,
    pub issuer_parameter: IssuerParameter,
}

/// Check a redirect and return its code: `state` first (RFC 6749 §10.12; a
/// redirect for another sign-in, or forged, is refused whatever it says),
/// then `iss` (RFC 9207; it came from the server this sign-in started with),
/// then the server's error, if it sent one, as `OAuthError::Authorization`.
pub fn accept_redirect(
    redirect: &Redirect,
    expected: &ExpectedRedirect<'_>,
) -> Result<String, OAuthError> {
    if redirect.state() != Some(expected.state) {
        return Err(OAuthError::StateMismatch {
            expected: expected.state.to_string(),
            actual: redirect.state().unwrap_or_default().to_string(),
        });
    }
    match (redirect.iss(), expected.issuer_parameter) {
        (Some(iss), _) if iss == expected.issuer => {}
        (None, IssuerParameter::NotAdvertised) => {}
        (actual, _) => {
            return Err(OAuthError::IssuerMismatch {
                expected: expected.issuer.to_string(),
                actual: actual.map(str::to_string),
            });
        }
    }
    match redirect {
        Redirect::Code { code, .. } => Ok(code.clone()),
        Redirect::Error {
            error, description, ..
        } => Err(OAuthError::Authorization {
            error: error.clone(),
            description: description.clone(),
        }),
    }
}

/// Decode a percent-encoded query value (`+` is a space).
fn url_decode(s: &str) -> String {
    let mut result = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let hi = bytes.next().and_then(hex_val);
            let lo = bytes.next().and_then(hex_val);
            if let (Some(h), Some(l)) = (hi, lo) {
                result.push(h << 4 | l);
            }
        } else if b == b'+' {
            result.push(b' ');
        } else {
            result.push(b);
        }
    }
    String::from_utf8(result)
        .unwrap_or_else(|e| String::from_utf8_lossy(&e.into_bytes()).into_owned())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ISSUER: &str = "https://auth.example.com";

    fn expected(issuer_parameter: IssuerParameter) -> ExpectedRedirect<'static> {
        ExpectedRedirect {
            state: "xyz",
            issuer: ISSUER,
            issuer_parameter,
        }
    }

    #[test]
    fn parses_a_code_with_state_and_issuer() {
        let r = Redirect::from_query("code=abc123&state=xyz&iss=https%3A%2F%2Fauth.example.com");
        assert_eq!(
            r,
            Some(Redirect::Code {
                code: "abc123".into(),
                state: Some("xyz".into()),
                iss: Some(ISSUER.into()),
            })
        );
    }

    #[test]
    fn decodes_percent_encoded_code() {
        let r = Redirect::from_query("code=a3da6f9f%3A4c264053%3ABUWSjR&state=xyz").unwrap();
        assert_eq!(
            accept_redirect(&r, &expected(IssuerParameter::NotAdvertised)).unwrap(),
            "a3da6f9f:4c264053:BUWSjR"
        );
    }

    #[test]
    fn parses_an_error() {
        let r = Redirect::from_query(
            "error=invalid_target&error_description=The+resource+is+not+served+here.&state=xyz",
        );
        assert_eq!(
            r,
            Some(Redirect::Error {
                error: "invalid_target".into(),
                description: "The resource is not served here.".into(),
                state: Some("xyz".into()),
                iss: None,
            })
        );
    }

    #[test]
    fn neither_code_nor_error_is_not_a_redirect() {
        assert_eq!(Redirect::from_query("state=xyz"), None);
        assert_eq!(Redirect::from_query(""), None);
    }

    #[test]
    fn parses_a_custom_scheme_url_and_drops_the_fragment() {
        let r = Redirect::from_url("com.neverlight.mail:/oauth?code=abc&state=xyz#frag").unwrap();
        assert_eq!(r.state(), Some("xyz"));
        assert_eq!(Redirect::from_url("com.neverlight.mail:/oauth"), None);
    }

    #[test]
    fn accepts_a_code_with_the_right_state_and_issuer() {
        let r =
            Redirect::from_query("code=abc&state=xyz&iss=https%3A%2F%2Fauth.example.com").unwrap();
        assert_eq!(
            accept_redirect(&r, &expected(IssuerParameter::Sent)).unwrap(),
            "abc"
        );
    }

    #[test]
    fn refuses_another_state_even_for_an_error() {
        for query in [
            "code=abc&state=other",
            "error=access_denied&state=other",
            "error=access_denied",
        ] {
            let r = Redirect::from_query(query).unwrap();
            let Err(OAuthError::StateMismatch { .. }) =
                accept_redirect(&r, &expected(IssuerParameter::NotAdvertised))
            else {
                panic!("{query} should be refused for its state");
            };
        }
    }

    #[test]
    fn refuses_another_issuer() {
        let r = Redirect::from_query("code=abc&state=xyz&iss=https%3A%2F%2Fevil.example").unwrap();
        let Err(OAuthError::IssuerMismatch { actual, .. }) =
            accept_redirect(&r, &expected(IssuerParameter::NotAdvertised))
        else {
            panic!("another issuer should be refused");
        };
        assert_eq!(actual.as_deref(), Some("https://evil.example"));
    }

    #[test]
    fn missing_issuer_is_refused_only_when_the_server_sends_it() {
        let r = Redirect::from_query("code=abc&state=xyz").unwrap();
        assert!(accept_redirect(&r, &expected(IssuerParameter::NotAdvertised)).is_ok());
        let Err(OAuthError::IssuerMismatch { actual: None, .. }) =
            accept_redirect(&r, &expected(IssuerParameter::Sent))
        else {
            panic!("a missing iss should be refused when the server sends it");
        };
    }

    #[test]
    fn an_error_with_the_right_state_is_the_servers_error() {
        let r = Redirect::from_query(
            "error=access_denied&error_description=No&state=xyz&iss=https%3A%2F%2Fauth.example.com",
        )
        .unwrap();
        let Err(OAuthError::Authorization { error, description }) =
            accept_redirect(&r, &expected(IssuerParameter::Sent))
        else {
            panic!("expected the server's error");
        };
        assert_eq!(
            (error.as_str(), description.as_str()),
            ("access_denied", "No")
        );
    }
}
