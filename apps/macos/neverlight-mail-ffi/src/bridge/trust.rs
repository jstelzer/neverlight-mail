//! Trusted senders (#215) for Swift: core's `trust`.

use neverlight_mail_core::email::OriginalBody;
use neverlight_mail_core::trust::{self, Decision, TrustLevel};

use super::declarations::trust::{FfiTrustDecision, FfiTrustLevel};
use super::original::FfiOriginal;

fn level(level: Option<TrustLevel>) -> FfiTrustLevel {
    match level {
        None => FfiTrustLevel::NotTrusted,
        Some(TrustLevel::Original) => FfiTrustLevel::Original,
        Some(TrustLevel::OriginalAndRemote) => FfiTrustLevel::OriginalAndRemote,
    }
}

pub fn ffi_trust_level(list: String, from: String) -> FfiTrustLevel {
    level(trust::level_for(&trust::decode(&list), &from))
}

pub fn ffi_trust_set(list: String, address: String, level: FfiTrustLevel) -> String {
    let mut list = trust::decode(&list);
    match level {
        FfiTrustLevel::NotTrusted => trust::untrust(&mut list, &address),
        FfiTrustLevel::Original => trust::trust(&mut list, &address, TrustLevel::Original),
        FfiTrustLevel::OriginalAndRemote => {
            trust::trust(&mut list, &address, TrustLevel::OriginalAndRemote)
        }
    }
    trust::encode(&list)
}

pub fn ffi_trust_addresses(list: String) -> Vec<String> {
    trust::decode(&list)
        .into_iter()
        .map(|t| t.address)
        .collect()
}

pub fn ffi_sender_of(from: String) -> Option<String> {
    trust::sender_of(&from)
}

impl FfiOriginal {
    pub fn trust_decision(&self, list: String) -> FfiTrustDecision {
        let OriginalBody::Html(original) = self.body() else {
            return FfiTrustDecision::NotTrusted;
        };
        match trust::decide(&trust::decode(&list), original) {
            None => FfiTrustDecision::NotTrusted,
            Some(Decision::Show(TrustLevel::Original)) => FfiTrustDecision::ShowOriginal,
            Some(Decision::Show(TrustLevel::OriginalAndRemote)) => FfiTrustDecision::ShowWithRemote,
            Some(Decision::Ask(why)) => FfiTrustDecision::Ask { why: why.message() },
        }
    }
}

#[cfg(test)]
#[path = "trust_tests.rs"]
mod tests;
