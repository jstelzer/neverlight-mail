use std::borrow::Cow;

use cosmic::iced::clipboard::mime::{AllowedMimeTypes, AsMimeTypes};

/// External file drop data (text/uri-list from file managers).
#[derive(Debug, Clone)]
pub struct DraggedFiles(pub String);

impl AllowedMimeTypes for DraggedFiles {
    fn allowed() -> Cow<'static, [String]> {
        Cow::Owned(vec!["text/uri-list".to_string()])
    }
}

impl TryFrom<(Vec<u8>, String)> for DraggedFiles {
    type Error = String;
    fn try_from((bytes, _mime): (Vec<u8>, String)) -> Result<Self, Self::Error> {
        String::from_utf8(bytes)
            .map(DraggedFiles)
            .map_err(|e| e.to_string())
    }
}

/// Internal drag data for moving a thread row to a folder.
#[derive(Debug, Clone)]
pub struct DraggedThread {
    pub source_account_id: String,
    pub thread_id: String,
    pub source_mailbox_id: String,
}

const NEVERLIGHT_MAIL_MIME: &str = "application/x-neverlight-mail-thread";

impl AsMimeTypes for DraggedThread {
    fn available(&self) -> Cow<'static, [String]> {
        Cow::Owned(vec![NEVERLIGHT_MAIL_MIME.to_string()])
    }

    fn as_bytes(&self, mime_type: &str) -> Option<Cow<'static, [u8]>> {
        if mime_type == NEVERLIGHT_MAIL_MIME {
            let s = format!(
                "{}\n{}\n{}",
                self.source_account_id, self.thread_id, self.source_mailbox_id
            );
            Some(Cow::Owned(s.into_bytes()))
        } else {
            None
        }
    }
}

impl AllowedMimeTypes for DraggedThread {
    fn allowed() -> Cow<'static, [String]> {
        Cow::Owned(vec![NEVERLIGHT_MAIL_MIME.to_string()])
    }
}

impl TryFrom<(Vec<u8>, String)> for DraggedThread {
    type Error = String;
    fn try_from((bytes, _mime): (Vec<u8>, String)) -> Result<Self, Self::Error> {
        let s = String::from_utf8(bytes).map_err(|e| e.to_string())?;
        let mut parts = s.splitn(3, '\n');
        let source_account_id = parts.next().ok_or("missing source_account_id")?.to_string();
        let thread_id = parts.next().ok_or("missing thread_id")?.to_string();
        let source_mailbox_id = parts.next().ok_or("missing source_mailbox_id")?.to_string();
        Ok(DraggedThread {
            source_account_id,
            thread_id,
            source_mailbox_id,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // -- DraggedFiles --

    #[test]
    fn dragged_files_allowed_mime() {
        let allowed = DraggedFiles::allowed();
        assert_eq!(allowed.as_ref(), &["text/uri-list"]);
    }

    #[test]
    fn dragged_files_try_from_valid() {
        let data = b"file:///home/user/doc.pdf\n".to_vec();
        let files = DraggedFiles::try_from((data, "text/uri-list".into())).unwrap();
        assert!(files.0.contains("file:///home/user/doc.pdf"));
    }

    #[test]
    fn dragged_files_try_from_invalid_utf8() {
        let data = vec![0xFF, 0xFE];
        assert!(DraggedFiles::try_from((data, "text/uri-list".into())).is_err());
    }

    // -- DraggedThread --

    #[test]
    fn dragged_message_roundtrip() {
        let msg = DraggedThread {
            source_account_id: "acc-1".to_string(),
            thread_id: "M12345".to_string(),
            source_mailbox_id: "mb-inbox".to_string(),
        };

        // Serialize
        let available = msg.available();
        assert_eq!(available.as_ref(), &[NEVERLIGHT_MAIL_MIME]);
        let bytes = msg.as_bytes(NEVERLIGHT_MAIL_MIME).unwrap();
        assert_eq!(bytes.as_ref(), b"acc-1\nM12345\nmb-inbox");

        // Deserialize
        let parsed =
            DraggedThread::try_from((bytes.into_owned(), NEVERLIGHT_MAIL_MIME.into())).unwrap();
        assert_eq!(parsed.source_account_id, "acc-1");
        assert_eq!(parsed.thread_id, "M12345");
        assert_eq!(parsed.source_mailbox_id, "mb-inbox");
    }

    #[test]
    fn dragged_message_roundtrip_with_colons_in_ids() {
        let msg = DraggedThread {
            source_account_id: "acc:1:foo".to_string(),
            thread_id: "M:12345:bar".to_string(),
            source_mailbox_id: "mb:inbox:baz".to_string(),
        };

        let bytes = msg.as_bytes(NEVERLIGHT_MAIL_MIME).unwrap();
        let parsed =
            DraggedThread::try_from((bytes.into_owned(), NEVERLIGHT_MAIL_MIME.into())).unwrap();
        assert_eq!(parsed.source_account_id, "acc:1:foo");
        assert_eq!(parsed.thread_id, "M:12345:bar");
        assert_eq!(parsed.source_mailbox_id, "mb:inbox:baz");
    }

    #[test]
    fn dragged_message_as_bytes_wrong_mime() {
        let msg = DraggedThread {
            source_account_id: "acc-1".to_string(),
            thread_id: "M1".to_string(),
            source_mailbox_id: "mb-1".to_string(),
        };
        assert!(msg.as_bytes("text/plain").is_none());
    }

    #[test]
    fn dragged_message_try_from_missing_separator() {
        let data = b"acc-only".to_vec();
        assert!(DraggedThread::try_from((data, NEVERLIGHT_MAIL_MIME.into())).is_err());
    }

    #[test]
    fn dragged_message_allowed_mime() {
        let allowed = DraggedThread::allowed();
        assert_eq!(allowed.as_ref(), &[NEVERLIGHT_MAIL_MIME]);
    }
}
