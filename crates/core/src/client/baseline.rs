//! Read a state token before a query whose result will drive a later write
//! or seed a changes cursor (#385).

use serde_json::json;

use super::{JmapClient, JmapError, JmapResponse, MethodCall};
use crate::engine::error::response;

impl JmapClient {
    /// A get after a query can see changes the query missed, even in one
    /// request (RFC 8620 §3.10). Read the type's state with an empty get
    /// first. Split it off when adding it would exceed maxCallsInRequest.
    pub(crate) async fn call_from_state(
        &self,
        get: &str,
        mut calls: Vec<MethodCall>,
    ) -> Result<(String, JmapResponse), JmapError> {
        let before = self.method(get, json!({ "ids": [] }), "before");
        let state = |reply: &JmapResponse| {
            response(reply, "before", get)?["state"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| JmapError::Protocol(format!("{get} returned no state")))
        };
        if calls.len() >= self.limits().max_calls_in_request {
            let base = state(&self.call(vec![before]).await?)?;
            return Ok((base, self.call(calls).await?));
        }
        calls.insert(0, before);
        let reply = self.call(calls).await?;
        Ok((state(&reply)?, reply))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::session::JmapSession;
    use crate::fake_jmap::FakeJmap;

    #[tokio::test]
    async fn a_full_request_can_read_its_state_separately() {
        let fake = FakeJmap::start().await;
        let session = JmapSession {
            max_calls_in_request: 1,
            ..JmapSession::for_test(fake.base())
        };
        let client = crate::test_http::client(fake.base(), session);
        fake.on("Email/get", |args| {
            assert_eq!(args["ids"], json!([]));
            json!({ "state": "e1", "list": [] })
        })
        .on("Email/query", |_| json!({ "ids": [] }));
        let query = client.method("Email/query", json!({}), "q");
        let (state, reply) = client
            .call_from_state("Email/get", vec![query])
            .await
            .expect("read");
        assert_eq!(state, "e1");
        assert_eq!(reply.method_responses[0].2, "q");
        assert_eq!(fake.methods(), ["Email/get", "Email/query"]);
    }
}
