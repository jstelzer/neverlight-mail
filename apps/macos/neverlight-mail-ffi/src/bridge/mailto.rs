//! `mailto:` links (#330) for Swift: core's `mailto::parse`.

use neverlight_mail_core::mailto;

use super::declarations::mailto::FfiMailto;

/// Read a link for compose, or say why it's refused.
pub fn ffi_parse_mailto(link: String) -> FfiMailto {
    match mailto::parse(&link) {
        Ok(request) => FfiMailto::Compose {
            notice: request.notice().unwrap_or_default(),
            to: request.to,
            cc: request.cc,
            bcc: request.bcc,
            subject: request.subject,
            body: request.body,
        },
        Err(why) => FfiMailto::Refused {
            why: why.to_string(),
        },
    }
}

#[cfg(test)]
#[path = "mailto_tests.rs"]
mod tests;
