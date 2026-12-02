//! Relaunch metadata contains only non-secret identifiers, never message content.
#[cfg(target_os = "macos")]
use super::NotificationError;
use serde::{Deserialize, Serialize};
use std::{
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::watch;
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchActivation {
    pub identity: String,
    pub room: String,
    pub thread: Option<String>,
    pub issued_ms: u64,
}
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}
impl LaunchActivation {
    pub fn new(identity: String, room: String, thread: Option<String>) -> Self {
        Self {
            identity,
            room,
            thread,
            issued_ms: now_ms(),
        }
    }
    pub fn valid(&self) -> bool {
        self.valid_at(now_ms())
    }
    fn valid_at(&self, now: u64) -> bool {
        !self.identity.is_empty()
            && self.identity.len() <= 4096
            && !self.room.is_empty()
            && self.room.len() <= 1024
            && self
                .thread
                .as_ref()
                .is_none_or(|r| !r.is_empty() && r.len() <= 1024)
            && self.issued_ms <= now.saturating_add(60_000)
            && now.saturating_sub(self.issued_ms) <= 24 * 60 * 60 * 1000
    }
    #[cfg(target_os = "macos")]
    pub(super) fn encode(&self) -> Result<String, NotificationError> {
        serde_json::to_string(self).map_err(|_| NotificationError)
    }
}
#[cfg(any(target_os = "macos", test))]
fn decode(payload: &str) -> Option<LaunchActivation> {
    parse(payload).filter(LaunchActivation::valid)
}
/// The stored target, valid or expired: used to find an account's own
/// notifications, not to open them.
#[cfg(any(target_os = "macos", test))]
pub(super) fn parse(payload: &str) -> Option<LaunchActivation> {
    if payload.len() > 8192 {
        return None;
    }
    serde_json::from_str(payload).ok()
}
fn queue() -> &'static watch::Sender<Option<LaunchActivation>> {
    static QUEUE: OnceLock<watch::Sender<Option<LaunchActivation>>> = OnceLock::new();
    QUEUE.get_or_init(|| watch::channel(None).0)
}
pub fn launch_activations() -> watch::Receiver<Option<LaunchActivation>> {
    queue().subscribe()
}
pub fn acknowledge_launch(target: &LaunchActivation) {
    queue().send_if_modified(|current| {
        if current.as_ref() == Some(target) {
            *current = None;
            true
        } else {
            false
        }
    });
}
/// Drops a deferred launch target, for example when another account is
/// opened. Delivered notifications stay: each still opens its own account.
pub fn clear_launch_activation() {
    queue().send_replace(None);
}
/// After signing out of one account: removes its deferred target and its
/// delivered notifications, identified by [`LaunchActivation::identity`] and
/// the account's instance. Other accounts' notifications stay.
pub fn clear_account_notifications(identity: &str, account: u128) {
    queue().send_if_modified(|current| {
        let ours = current
            .as_ref()
            .is_some_and(|target| target.identity == identity);
        if ours {
            *current = None;
        }
        ours
    });
    #[cfg(target_os = "macos")]
    super::macos::clear_account(identity.to_owned(), account);
    #[cfg(not(target_os = "macos"))]
    let _ = account;
}
#[cfg(any(target_os = "macos", test))]
pub(super) fn receive_launch(payload: &str) {
    if let Some(target) = decode(payload) {
        queue().send_replace(Some(target));
    }
}
/// Install before application launch completion, and again after GPUI Kit
/// initialises: Kit registers GPUI's own notification delegate, which replaces
/// this one (#82). Does not request permission.
pub fn initialize_activation() {
    #[cfg(target_os = "macos")]
    super::macos::initialize();
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launch_metadata_round_trips_without_content_and_expires() {
        let target = LaunchActivation::new(
            "account-device".into(),
            "!r:example.org".into(),
            Some("$root".into()),
        );
        let payload = serde_json::to_string(&target).unwrap();
        assert!(decode(&payload).is_some());
        assert!(target.valid_at(target.issued_ms + 24 * 60 * 60 * 1000));
        assert!(!target.valid_at(target.issued_ms + 24 * 60 * 60 * 1000 + 1));
        assert!(!target.valid_at(target.issued_ms.saturating_sub(60_001)));
        assert!(decode(&"x".repeat(8193)).is_none());
        assert!(decode("{\"body\":\"private\"}").is_none());
        // An expired target is not opened, but still identifies its account.
        let mut expired = target.clone();
        expired.issued_ms = 0;
        let payload = serde_json::to_string(&expired).unwrap();
        assert!(decode(&payload).is_none());
        assert!(parse(&payload).is_some_and(|found| found.identity == target.identity));
    }
    #[test]
    fn cold_responses_wait_for_a_late_subscriber_and_old_ack_cannot_drop_a_new_click() {
        let first = LaunchActivation::new("first-device".into(), "!first:example.org".into(), None);
        receive_launch(&serde_json::to_string(&first).unwrap());
        let receiver = launch_activations();
        assert!(receiver.borrow().as_ref() == Some(&first));
        let second = LaunchActivation::new(
            "second-device".into(),
            "!second:example.org".into(),
            Some("$root".into()),
        );
        receive_launch(&serde_json::to_string(&second).unwrap());
        acknowledge_launch(&first);
        assert!(receiver.borrow().as_ref() == Some(&second));
        acknowledge_launch(&second);
        assert!(receiver.borrow().is_none());

        // Signing out of one account drops only that account's deferred click.
        receive_launch(&serde_json::to_string(&second).unwrap());
        clear_account_notifications("first-device", 1);
        assert!(
            receiver.borrow().as_ref() == Some(&second),
            "another account's"
        );
        clear_account_notifications("second-device", 2);
        assert!(receiver.borrow().is_none());
    }
}
