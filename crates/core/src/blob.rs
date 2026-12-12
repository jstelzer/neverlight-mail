//! Blob upload and download (RFC 8620 §6), on the client's stream
//! connection: no total timeout, so a large attachment takes as long as it
//! takes.

use serde_json::Value;

use crate::engine::client::{JmapClient, retry_after};
use crate::engine::error::JmapError;

impl JmapClient {
    /// Upload a blob (RFC 8620 §6.1). Returns the blob ID.
    pub async fn upload_blob(&self, data: &[u8], content_type: &str) -> Result<String, JmapError> {
        let endpoints = self.endpoints();
        let url = endpoints
            .upload_url
            .replace("{accountId}", &self.account_id);
        let _in_flight = endpoints
            .gates
            .uploads
            .acquire()
            .await
            .map_err(|_| JmapError::Protocol("upload gate closed".into()))?;

        let auth = self.auth_header().await;
        let resp = self
            .stream_http
            .post(&url)
            .header(reqwest::header::AUTHORIZATION, &auth)
            .header("Content-Type", content_type)
            .body(data.to_vec())
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(JmapError::from_status(resp.status(), retry_after(&resp)));
        }

        let body: Value = crate::engine::client::read_json(resp).await?;
        body.get("blobId")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| JmapError::Protocol("Missing blobId in upload response".into()))
    }

    /// Download a blob (RFC 8620 §6.2). Returns raw bytes.
    pub async fn download_blob(&self, blob_id: &str) -> Result<Vec<u8>, JmapError> {
        let url = self
            .endpoints()
            .download_url
            .replace("{accountId}", &self.account_id)
            .replace("{blobId}", blob_id)
            .replace("{name}", "download")
            .replace("{type}", "application/octet-stream");

        let auth = self.auth_header().await;
        let resp = self
            .stream_http
            .get(&url)
            .header(reqwest::header::AUTHORIZATION, &auth)
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(JmapError::from_status(resp.status(), retry_after(&resp)));
        }

        Ok(resp.bytes().await?.to_vec())
    }
}
