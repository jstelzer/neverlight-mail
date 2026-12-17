use super::error::{CacheError, sqlite};
use rusqlite::{Connection, Transaction};

use crate::engine::models::AttachmentData;

pub(super) fn do_load_body(
    conn: &Connection,
    account_id: &str,
    email_id: &str,
) -> Result<Option<(String, String, Vec<AttachmentData>)>, CacheError> {
    let row_result = conn.query_row(
        "SELECT body_rendered, body_markdown FROM messages WHERE account_id = ?1 AND email_id = ?2",
        rusqlite::params![account_id, email_id],
        |row| {
            Ok((
                row.get::<_, Option<String>>("body_rendered")?,
                row.get::<_, Option<String>>("body_markdown")?,
            ))
        },
    );

    let (body_plain, body_markdown) = match row_result {
        Ok((Some(plain), md)) => (plain, md.unwrap_or_default()),
        Ok((None, _)) => return Ok(None),
        Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
        Err(e) => return Err(sqlite("Cache body load error")(e)),
    };

    let mut stmt = conn
        .prepare(
            "SELECT idx, filename, mime_type, data FROM attachments
             WHERE account_id = ?1 AND email_id = ?2 ORDER BY idx",
        )
        .map_err(sqlite("Cache prepare error"))?;

    let rows = stmt
        .query_map(rusqlite::params![account_id, email_id], |row| {
            // Cached before names were cleaned on decode: clean them here too.
            Ok(AttachmentData {
                filename: crate::engine::attachment::safe_filename(
                    &row.get::<_, String>("filename")?,
                ),
                mime_type: row.get("mime_type")?,
                data: row.get("data")?,
            })
        })
        .map_err(sqlite("Cache query error"))?;

    let mut attachments = Vec::new();
    for row in rows {
        attachments.push(row.map_err(sqlite("Cache row error"))?);
    }

    Ok(Some((body_markdown, body_plain, attachments)))
}

pub(super) fn do_save_body(
    conn: &Connection,
    account_id: &str,
    email_id: &str,
    body_markdown: &str,
    body_plain: &str,
    attachments: &[AttachmentData],
) -> Result<(), CacheError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(sqlite("Cache tx error"))?;

    tx.execute(
        "UPDATE messages SET body_rendered = ?1, body_markdown = ?2
         WHERE account_id = ?3 AND email_id = ?4",
        rusqlite::params![body_plain, body_markdown, account_id, email_id],
    )
    .map_err(sqlite("Cache body save error"))?;

    tx.execute(
        "DELETE FROM attachments WHERE account_id = ?1 AND email_id = ?2",
        rusqlite::params![account_id, email_id],
    )
    .map_err(sqlite("Cache attachment delete error"))?;

    let mut stmt = tx
        .prepare(
            "INSERT INTO attachments (account_id, email_id, idx, filename, mime_type, data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .map_err(sqlite("Cache prepare error"))?;

    for (i, att) in attachments.iter().enumerate() {
        stmt.execute(rusqlite::params![
            account_id,
            email_id,
            i as i32,
            att.filename,
            att.mime_type,
            att.data,
        ])
        .map_err(sqlite("Cache attachment insert error"))?;
    }
    drop(stmt);

    tx.commit().map_err(sqlite("Cache commit error"))?;
    Ok(())
}

/// Migration step: drop cached bodies whose plain text is a stub, such as a
/// newsletter's "view in browser" part. They were saved before
/// `render_email_plain` skipped such a part for the HTML (#233), so search
/// indexed the stub. Dropped, the next view fetches and renders them again.
/// A short plain-only message is dropped too and comes back the same. Run
/// again whenever `is_junk_plain` rejects more (#285: a plain part that's
/// the HTML's stylesheet).
pub(super) fn drop_stub_bodies(tx: &Transaction) -> rusqlite::Result<()> {
    let stubs: Vec<i64> = tx
        .prepare("SELECT rowid, body_rendered FROM messages WHERE body_rendered IS NOT NULL")?
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>("rowid")?,
                row.get::<_, String>("body_rendered")?,
            ))
        })?
        .filter_map(|row| match row {
            Ok((rowid, body)) if neverlight_mail_html_safe_md::is_junk_plain(&body) => {
                Some(Ok(rowid))
            }
            Ok(_) => None,
            Err(e) => Some(Err(e)),
        })
        .collect::<rusqlite::Result<_>>()?;
    let mut drop = tx.prepare(
        "UPDATE messages SET body_rendered = NULL, body_markdown = NULL WHERE rowid = ?1",
    )?;
    for rowid in stubs {
        drop.execute([rowid])?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "body_queries_tests.rs"]
mod tests;
