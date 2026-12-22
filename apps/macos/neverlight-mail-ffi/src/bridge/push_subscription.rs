//! Push to the iOS app through the APNs relay (#311) for Swift: core's
//! `push_subscription`.

use neverlight_mail_core::push_subscription::{self, Listed, PushTarget, Subscribed};

use super::declarations::{
    FfiListedSubscription, FfiPushAccess, FfiPushTarget, FfiSubscribed, FfiSubscriptionState,
    FfiUnsubscribed,
};
use super::error::guarded;
use super::ffi::FfiError;
use super::types::FfiJmapSession;

impl From<FfiPushTarget> for PushTarget {
    fn from(t: FfiPushTarget) -> Self {
        PushTarget {
            device_client_id: t.device_client_id,
            url: t.url,
            p256dh: t.p256dh,
            auth: t.auth,
        }
    }
}

impl From<Subscribed> for FfiSubscribed {
    fn from(s: Subscribed) -> Self {
        match s {
            Subscribed::Verified { id } => FfiSubscribed {
                id,
                state: FfiSubscriptionState::Verified,
            },
            Subscribed::AwaitsVerification { id } => FfiSubscribed {
                id,
                state: FfiSubscriptionState::AwaitsVerification,
            },
        }
    }
}

/// Every subscription the credentials have (#366), read one at a time.
pub struct FfiSubscriptionList {
    list: Vec<Listed>,
}

impl FfiSubscriptionList {
    pub(super) fn new(list: Vec<Listed>) -> Self {
        Self { list }
    }

    pub fn subscription_count(&self) -> usize {
        self.list.len()
    }

    pub fn subscription_at(&self, index: usize) -> Option<FfiListedSubscription> {
        self.list.get(index).map(|s| FfiListedSubscription {
            id: s.id.clone(),
            device_client_id: s.device_client_id.clone(),
            host: s.host.clone(),
            expires: s.expires.map(|t| t.to_string()),
            types: s.types.as_ref().map(|t| t.join(",")),
        })
    }
}

impl FfiJmapSession {
    pub async fn push_subscriptions(&self) -> Result<FfiSubscriptionList, FfiError> {
        guarded(async move {
            Ok(FfiSubscriptionList::new(
                push_subscription::listed(&self.client).await?,
            ))
        })
        .await
    }

    pub async fn push_access(&self) -> Result<FfiPushAccess, FfiError> {
        guarded(async move {
            let access = self.client.access().await;
            Ok(FfiPushAccess {
                api_url: access.api_url,
                account_id: access.account_id,
                authorization: access.authorization,
                valid_until: access.valid_until.map(|t| t.to_string()),
            })
        })
        .await
    }

    pub async fn push_destroy(&self, id: String) -> Result<FfiUnsubscribed, FfiError> {
        guarded(async move {
            push_subscription::destroy(&self.client, &id).await?;
            Ok(FfiUnsubscribed { destroyed: 1 })
        })
        .await
    }

    pub async fn push_subscribe(
        &self,
        target: FfiPushTarget,
        verified: Option<String>,
    ) -> Result<FfiSubscribed, FfiError> {
        guarded(async move {
            let target = PushTarget::from(target);
            let subscribed =
                push_subscription::subscribe(&self.client, &target, verified.as_deref()).await?;
            Ok(subscribed.into())
        })
        .await
    }

    pub async fn push_verify(&self, id: String, code: String) -> Result<FfiSubscribed, FfiError> {
        guarded(async move {
            push_subscription::verify(&self.client, &id, &code).await?;
            Ok(Subscribed::Verified { id }.into())
        })
        .await
    }

    pub fn push_account_id(&self) -> String {
        self.client.account_id.clone()
    }

    pub async fn push_unsubscribe(
        &self,
        device_client_id: String,
    ) -> Result<FfiUnsubscribed, FfiError> {
        guarded(async move {
            let destroyed = push_subscription::unsubscribe(&self.client, &device_client_id).await?;
            Ok(FfiUnsubscribed {
                destroyed: u32::try_from(destroyed).unwrap_or(u32::MAX),
            })
        })
        .await
    }
}

// For the Swift boundary tests (#33): through the real conversions.

/// Core's `Subscribed` in `state`, through the real conversion (#311).
pub fn ffi_fixture_subscribed(
    state: super::declarations::FfiSubscriptionState,
) -> super::declarations::FfiSubscribed {
    use super::declarations::FfiSubscriptionState;
    use neverlight_mail_core::push_subscription::Subscribed;
    let id = "sub-1".to_owned();
    match state {
        FfiSubscriptionState::Verified => Subscribed::Verified { id },
        FfiSubscriptionState::AwaitsVerification => Subscribed::AwaitsVerification { id },
    }
    .into()
}

/// A push target through core's `PushTarget` and back.
pub fn ffi_fixture_echo_push_target(
    value: super::declarations::FfiPushTarget,
) -> super::declarations::FfiPushTarget {
    let target = neverlight_mail_core::push_subscription::PushTarget::from(value);
    super::declarations::FfiPushTarget {
        device_client_id: target.device_client_id,
        url: target.url,
        p256dh: target.p256dh,
        auth: target.auth,
    }
}

/// Three subscriptions (#366): this install's, expiring; another with a
/// Unicode device id; one for every type, with no host.
pub fn ffi_fixture_subscription_list() -> FfiSubscriptionList {
    use neverlight_mail_core::push_subscription::Listed;
    let listed = |id: &str, device: &str, host: &str, expires: Option<&str>, types| Listed {
        id: id.into(),
        device_client_id: device.into(),
        host: host.into(),
        expires: expires.map(|t| t.parse().expect("fixture timestamp")),
        types,
    };
    FfiSubscriptionList::new(vec![
        listed(
            "s1",
            "neverlight-ios-1",
            "apn.example",
            Some("2026-12-25T00:00:00Z"),
            Some(vec!["EmailDelivery".into()]),
        ),
        listed(
            "s2",
            super::fixtures::UNICODE,
            "relay.example:8443",
            None,
            Some(vec!["EmailDelivery".into(), "Mailbox".into()]),
        ),
        listed("s3", "other", "", None, None),
    ])
}

pub fn ffi_fixture_echo_push_access(
    value: super::declarations::FfiPushAccess,
) -> super::declarations::FfiPushAccess {
    value
}

pub fn ffi_fixture_echo_unsubscribed(
    value: super::declarations::FfiUnsubscribed,
) -> super::declarations::FfiUnsubscribed {
    value
}
