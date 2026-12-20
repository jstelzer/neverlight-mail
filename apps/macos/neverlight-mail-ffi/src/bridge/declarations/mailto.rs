//! `mailto:` links (#330): core's `mailto::parse`, for a link another app
//! sends or one followed in a message. Bridge code lives in `bridge/mailto.rs`.

use super::super::*;

#[swift_bridge::bridge]
mod ffi_mailto {
    enum FfiMailto {
        // What compose starts with. `notice`: what the link had that compose
        // doesn't take (other fields); empty when nothing was left out.
        Compose {
            to: String,
            cc: String,
            bcc: String,
            subject: String,
            body: String,
            notice: String,
        },
        // The link was refused, and why.
        Refused {
            why: String,
        },
    }

    extern "Rust" {
        // Nothing is sent or fetched: this only reads the link.
        fn ffi_parse_mailto(link: String) -> FfiMailto;
    }
}

pub(in crate::bridge) use ffi_mailto::FfiMailto;
