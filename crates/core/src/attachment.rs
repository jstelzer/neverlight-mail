//! Files from disk as attachments, for compose in COSMIC and the TUI.

use std::path::Path;

use crate::models::AttachmentData;

/// Read the file at `path` as an attachment named after it.
pub async fn read_file(path: &Path) -> Result<AttachmentData, String> {
    let data = tokio::fs::read(path)
        .await
        .map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
    let filename = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "attachment".into());
    Ok(AttachmentData {
        filename,
        mime_type: mime_type_for(path).to_owned(),
        data,
    })
}

/// The MIME type for a file, from its extension; `application/octet-stream`
/// when it's unknown or missing.
pub fn mime_type_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("pdf") => "application/pdf",
        Some("zip") => "application/zip",
        Some("gz" | "gzip") => "application/gzip",
        Some("tar") => "application/x-tar",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        Some("txt") => "text/plain",
        Some("html" | "htm") => "text/html",
        Some("css") => "text/css",
        Some("csv") => "text/csv",
        Some("json") => "application/json",
        Some("xml") => "application/xml",
        Some("doc") => "application/msword",
        Some("docx") => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        Some("xls") => "application/vnd.ms-excel",
        Some("xlsx") => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        Some("odt") => "application/vnd.oasis.opendocument.text",
        Some("ods") => "application/vnd.oasis.opendocument.spreadsheet",
        Some("mp3") => "audio/mpeg",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mime_types_come_from_the_extension() {
        let mime = |p: &str| mime_type_for(Path::new(p));
        assert_eq!(mime("file.pdf"), "application/pdf");
        assert_eq!(mime("photo.jpg"), "image/jpeg");
        assert_eq!(mime("photo.JPEG"), "image/jpeg");
        assert_eq!(mime("doc.txt"), "text/plain");
        assert_eq!(mime("unknown.xyz"), "application/octet-stream");
        assert_eq!(mime("noext"), "application/octet-stream");
    }

    #[tokio::test]
    async fn a_file_reads_with_its_name_and_type() {
        let dir = std::env::temp_dir().join(format!("nl-attach-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("notes.txt");
        std::fs::write(&path, b"hello").expect("write");
        let a = read_file(&path).await.expect("read");
        assert_eq!(
            (a.filename.as_str(), a.mime_type.as_str()),
            ("notes.txt", "text/plain")
        );
        assert_eq!(a.data, b"hello");
        assert!(read_file(&dir.join("missing")).await.is_err());
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }
}
