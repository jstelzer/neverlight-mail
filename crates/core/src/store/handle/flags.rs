//! Flags (`flag_queries`): optimistic local flags with a pending op, and
//! confirming, reverting or expiring them.

use crate::engine::store::CacheHandle;
use crate::engine::store::error::CacheError;

use crate::engine::store::commands::CacheCmd;
use crate::engine::store::state_base::StateBase;

impl CacheHandle {
    pub async fn update_flags(
        &self,
        account_id: String,
        email_id: String,
        flags_local: u8,
        pending_op: String,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::UpdateFlags {
            account_id,
            email_id,
            flags_local,
            pending_op,
            reply,
        })
        .await
    }

    pub(crate) async fn clear_pending_op(
        &self,
        account_id: String,
        email_id: String,
        flags_server: u8,
        base: StateBase,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::ClearPendingOp {
            account_id,
            email_id,
            flags_server,
            base,
            reply,
        })
        .await
    }

    pub async fn revert_pending_op(
        &self,
        account_id: String,
        email_id: String,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::RevertPendingOp {
            account_id,
            email_id,
            reply,
        })
        .await
    }

    /// Expire pending ops older than `max_age_secs`.
    pub async fn expire_pending_ops(
        &self,
        account_id: String,
        max_age_secs: i64,
    ) -> Result<u64, CacheError> {
        self.ask(|reply| CacheCmd::ExpirePendingOps {
            account_id,
            max_age_secs,
            reply,
        })
        .await
    }
}

#[cfg(test)]
#[path = "flags_tests.rs"]
mod tests;
