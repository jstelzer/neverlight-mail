//! The auto-reply's bridge (#178): read it, edit it as core's
//! `VacationForm`, save it. Bridge code lives in `bridge/vacation.rs`.

use super::super::*;
use super::ffi::FfiError;

#[swift_bridge::bridge]
mod ffi_vacation {
    enum FfiAutoReply {
        On,
        Off,
    }

    // The auto-reply as its form edits it (core's VacationForm): the first
    // day away and the day back as local YYYY-MM-DD days, blank for none;
    // a blank subject leaves it to the server.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiVacationForm {
        reply: FfiAutoReply,
        from: String,
        back: String,
        subject: String,
        text: String,
    }

    #[swift_bridge(already_declared)]
    enum FfiError {}

    extern "Rust" {
        #[swift_bridge(already_declared)]
        type FfiJmapSession;

        // The account's auto-reply, as its server has it.
        async fn vacation(self: &FfiJmapSession) -> Result<FfiVacation, FfiError>;
        // Save it; returns what was saved.
        async fn save_vacation(
            self: &FfiJmapSession,
            vacation: FfiVacation,
        ) -> Result<FfiVacation, FfiError>;
    }

    extern "Rust" {
        // An account's auto-reply, or that its server (or its sign-in)
        // doesn't offer one.
        type FfiVacation;

        // Its form; None where there's no auto-reply.
        fn vacation_form(&self) -> Option<FfiVacationForm>;
        // What it does now, while it's on ("replying until 2027-01-03").
        fn vacation_summary(&self) -> Option<String>;
        // The auto-reply the form says, starting from this one (a day left
        // as it was keeps its time). Failed, naming the text, for a day
        // that isn't one.
        fn vacation_edited(&self, form: FfiVacationForm) -> Result<FfiVacation, FfiError>;
    }

    // For the Swift boundary tests (fixtures.rs, #33).
    extern "Rust" {
        fn ffi_fixture_vacation() -> FfiVacation;
    }
}

pub(in crate::bridge) use ffi_vacation::{FfiAutoReply, FfiVacationForm};
