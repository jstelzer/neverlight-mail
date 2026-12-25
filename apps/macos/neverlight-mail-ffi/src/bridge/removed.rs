//! Accounts removed in this run. Work Swift started for one can't be
//! cancelled from there (a cancelled Swift task leaves the Rust call going),
//! so what must stop watches here.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use tokio::sync::watch;

use super::ffi::FfiError;

static REMOVED: LazyLock<watch::Sender<BTreeSet<String>>> =
    LazyLock::new(|| watch::Sender::new(BTreeSet::new()));

/// The account is gone: stop its work.
pub(super) fn mark(account_id: &str) {
    REMOVED.send_modify(|ids| {
        ids.insert(account_id.to_owned());
    });
}

/// Run `work` until it ends or the account is removed. Never begun for one
/// removed already.
pub(super) async fn unless_removed<T>(
    account_id: &str,
    work: impl Future<Output = Result<T, FfiError>>,
) -> Result<T, FfiError> {
    let mut ids = REMOVED.subscribe();
    tokio::select! {
        biased;
        _ = ids.wait_for(|ids| ids.contains(account_id)) => {
            Err("The account was removed".into())
        }
        done = work => done,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[tokio::test]
    async fn a_removal_stops_the_accounts_work_and_no_others() {
        let other = async { Ok(1) };
        mark("removed-tests-gone");
        assert_eq!(
            unless_removed("removed-tests-kept", other).await.unwrap(),
            1
        );

        let begun = Cell::new(false);
        let late = unless_removed("removed-tests-gone", async {
            begun.set(true);
            Ok(())
        });
        assert!(late.await.is_err());
        assert!(!begun.get(), "never begun once it's removed");
    }

    #[tokio::test]
    async fn work_under_way_stops_when_its_account_goes() {
        let work = unless_removed(
            "removed-tests-later",
            std::future::pending::<Result<(), _>>(),
        );
        let removal = async { mark("removed-tests-later") };
        let (stopped, ()) = tokio::join!(work, removal);
        assert!(stopped.is_err());
    }
}
