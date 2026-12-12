use super::*;

const ALL_RECOVERY: [Recovery; 5] = [
    Recovery::Reconnect,
    Recovery::RetryLater,
    Recovery::NeedsCredentials,
    Recovery::Resync,
    Recovery::Permanent,
];

#[test]
fn the_whole_table() {
    use Response::*;
    // Rows: Recovery in ALL_RECOVERY order; columns: Connect, Sync, Action.
    let expected = [
        [Reconnect, Reconnect, Reconnect],
        [Reconnect, RetryLater, Report],
        [PromptCredentials, PromptCredentials, PromptCredentials],
        [Reconnect, Resync, Resync],
        [Report, Report, Report],
    ];
    for (recovery, row) in ALL_RECOVERY.iter().zip(expected) {
        for (doing, want) in [Doing::Connect, Doing::Sync, Doing::Action].iter().zip(row) {
            assert_eq!(
                respond(*recovery, *doing),
                want,
                "{recovery:?} while {doing:?}"
            );
        }
    }
}

#[test]
fn a_rejected_credential_never_loops() {
    for doing in [Doing::Connect, Doing::Sync, Doing::Action] {
        assert_eq!(
            respond(Recovery::NeedsCredentials, doing),
            Response::PromptCredentials
        );
    }
}

#[test]
fn a_busy_server_keeps_the_session_once_connected() {
    assert_ne!(
        respond(Recovery::RetryLater, Doing::Sync),
        Response::Reconnect
    );
    assert_ne!(
        respond(Recovery::RetryLater, Doing::Action),
        Response::Reconnect
    );
}
