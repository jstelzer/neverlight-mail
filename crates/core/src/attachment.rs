//! Attachments and files on disk: reading a file to attach it, and saving a
//! received attachment.
//!
//! A received attachment's name comes from the sender. Core cleans it
//! ([`safe_filename`]) when it decodes or loads an attachment, so a name like
//! `../../.bashrc` never reaches a frontend, and [`save`] cleans it again and
//! never replaces an existing file.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use tokio::io::AsyncWriteExt;

use crate::models::AttachmentData;

/// The longest file name `safe_filename` returns, in bytes.
const MAX_NAME_BYTES: usize = 200;
/// How many ` (n)` variants `save` tries before giving up.
const MAX_NAME_TRIES: u32 = 1000;

/// A sender's attachment name made safe to use as a file name: its last
/// path component, without control characters or leading dots (no hidden
/// files, no `..`), at most `MAX_NAME_BYTES` long with its extension kept;
/// `attachment` when nothing is left.
pub fn safe_filename(raw: &str) -> String {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let visible: String = last.chars().filter(|c| !c.is_control()).collect();
    let name = visible.trim().trim_start_matches('.').trim_start();
    if name.is_empty() {
        return "attachment".into();
    }
    if name.len() <= MAX_NAME_BYTES {
        return name.to_string();
    }
    let (stem, ext) = split_extension(name);
    let ext = if ext.len() <= 16 { ext } else { "" };
    let mut end = MAX_NAME_BYTES - ext.len();
    while !stem.is_char_boundary(end.min(stem.len())) {
        end -= 1;
    }
    format!("{}{ext}", &stem[..end.min(stem.len())])
}

/// Write `attachment` into `dir` under its safe name, never replacing a
/// file: when the name is taken, ` (1)`, ` (2)`, … go before its extension.
/// Returns where it was written.
pub async fn save(dir: &Path, attachment: &AttachmentData) -> Result<PathBuf, String> {
    let name = safe_filename(&attachment.filename);
    let (stem, ext) = split_extension(&name);
    for n in 0..MAX_NAME_TRIES {
        let path = match n {
            0 => dir.join(&name),
            n => dir.join(format!("{stem} ({n}){ext}")),
        };
        // `create_new` fails on any existing entry, a symlink included.
        let file = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .await;
        let mut file = match file {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Couldn't save {}: {e}", path.display())),
        };
        let written = match file.write_all(&attachment.data).await {
            Ok(()) => file.flush().await,
            Err(e) => Err(e),
        };
        if let Err(e) = written {
            drop(file);
            // Don't leave a partial file behind; the write error is the news.
            let _ = tokio::fs::remove_file(&path).await;
            return Err(format!("Couldn't save {}: {e}", path.display()));
        }
        return Ok(path);
    }
    Err(format!(
        "Couldn't save {name}: {MAX_NAME_TRIES} files by that name in {}",
        dir.display()
    ))
}

/// `report.pdf` → (`report`, `.pdf`); a name with no dot after its first
/// character has no extension.
fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    }
}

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

    #[test]
    fn a_hostile_name_becomes_a_plain_file_name() {
        assert_eq!(safe_filename("../../.bashrc"), "bashrc");
        assert_eq!(safe_filename("/etc/passwd"), "passwd");
        assert_eq!(safe_filename("..\\..\\boot.ini"), "boot.ini");
        assert_eq!(safe_filename("evil/"), "attachment");
        assert_eq!(safe_filename(".."), "attachment");
        assert_eq!(safe_filename(""), "attachment");
        assert_eq!(safe_filename("  "), "attachment");
        assert_eq!(safe_filename("a\nb\u{7}c.txt"), "abc.txt");
        assert_eq!(safe_filename("Report (final).pdf"), "Report (final).pdf");
    }

    #[test]
    fn a_long_name_is_cut_but_keeps_its_extension() {
        let name = safe_filename(&format!("{}.pdf", "é".repeat(300)));
        assert!(name.len() <= MAX_NAME_BYTES);
        assert!(name.ends_with("é.pdf"));
    }

    #[tokio::test]
    async fn save_never_replaces_a_file_or_leaves_its_folder() {
        let dir = std::env::temp_dir().join(format!("nl-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let att = |name: &str, data: &[u8]| AttachmentData {
            filename: name.into(),
            mime_type: "text/plain".into(),
            data: data.to_vec(),
        };
        let first = save(&dir, &att("../notes.txt", b"one"))
            .await
            .expect("save");
        let second = save(&dir, &att("notes.txt", b"two")).await.expect("save");
        assert_eq!(first, dir.join("notes.txt"));
        assert_eq!(second, dir.join("notes (1).txt"));
        assert_eq!(std::fs::read(&first).expect("read"), b"one");
        assert_eq!(std::fs::read(&second).expect("read"), b"two");
        std::fs::remove_dir_all(&dir).expect("cleanup");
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
