//! The original HTML (#35) for Swift: core's `email::get_original`.

use super::error::guarded;
use neverlight_mail_core::email::{self, InlinePart, Original, OriginalBody};

use super::declarations::FfiOriginalKind;
use super::ffi::FfiError;
use super::types::FfiJmapSession;

/// What "Show original" has to show.
pub struct FfiOriginal {
    body: OriginalBody,
}

impl FfiOriginal {
    pub(super) fn new(body: OriginalBody) -> Self {
        Self { body }
    }

    pub(super) fn body(&self) -> &OriginalBody {
        &self.body
    }

    fn parts(&self) -> &[InlinePart] {
        match &self.body {
            OriginalBody::Html(original) => &original.parts,
            OriginalBody::NoHtml | OriginalBody::Unshowable(_) => &[],
        }
    }

    pub fn kind(&self) -> FfiOriginalKind {
        match self.body {
            OriginalBody::Html(_) => FfiOriginalKind::Html,
            OriginalBody::NoHtml => FfiOriginalKind::NoHtml,
            OriginalBody::Unshowable(_) => FfiOriginalKind::Unshowable,
        }
    }

    pub fn html(&self) -> String {
        match &self.body {
            OriginalBody::Html(Original { html, .. }) => html.clone(),
            OriginalBody::NoHtml | OriginalBody::Unshowable(_) => String::new(),
        }
    }

    pub fn unshowable_reason(&self) -> String {
        match &self.body {
            OriginalBody::Unshowable(why) => why.clone(),
            OriginalBody::Html(_) | OriginalBody::NoHtml => String::new(),
        }
    }

    pub fn part_count(&self) -> usize {
        self.parts().len()
    }

    pub fn part_content_id(&self, index: usize) -> String {
        self.parts()
            .get(index)
            .map(|p| p.content_id.clone())
            .unwrap_or_default()
    }

    pub fn part_mime_type(&self, index: usize) -> String {
        self.parts()
            .get(index)
            .map(|p| p.mime_type.clone())
            .unwrap_or_default()
    }

    pub fn part_data(&self, index: usize) -> Vec<u8> {
        self.parts()
            .get(index)
            .map(|p| p.data.clone())
            .unwrap_or_default()
    }
}

impl FfiJmapSession {
    pub async fn fetch_original(&self, email_id: String) -> Result<FfiOriginal, FfiError> {
        guarded(async move {
            let body = email::get_original(&self.client, &email_id).await?;
            Ok(FfiOriginal::new(body))
        })
        .await
    }
}

#[cfg(test)]
#[path = "original_tests.rs"]
mod tests;
