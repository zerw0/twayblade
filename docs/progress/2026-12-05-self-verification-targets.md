# Verify with another device: signed sessions only

## Problem

"Use another device" on an unverified session waited forever while an
iOS FluffyChat session, open in the foreground and showing itself as
"Verified", never got a prompt. The Matrix Rust SDK sends a self-verification
request only to sessions signed by the account's self-signing key, and sends
nothing when there are none. That FluffyChat session had been trusted only
locally and never signed (it lacked the private cross-signing keys), so it was
never a recipient. Twayblade offered the choice whenever any other session
existed, and its sessions list counted locally trusted sessions as verified.

## Behaviour

- `Security::request_self_verification` queries the account's identity, counts
  other sessions and those signed by the account, and returns
  `SecurityError::NoSignedSession` when none is signed. The app shows "None of
  your other sessions can approve this one. Use your recovery key instead."
- "Use another device" is offered only when another session is signed
  (`DeviceRow::signed`).
- A session's "verified" label requires cross-signing trust
  (`is_verified_with_cross_signing`), not local trust.
- Starting a new request withdraws our own earlier unanswered one, so the
  screen tracks the request that was just sent.
- Diagnostics (`TWAYBLADE_LOG`) record `sessions`/`targets` counts, request
  acceptance and cancellations as `cancel_code`/`by_us`. Numbers only.

## Verified

- `cargo fmt`, `cargo clippy --workspace --all-targets --all-features -D warnings`.
- `cargo test --workspace --all-features` with `RUST_MIN_STACK=8388608`
  (as in CI), including the new UI test
  `other_device_choice_needs_a_signed_session`.
- Local Synapse (`tests/integration/run.sh security`): the SAS stage now
  starts with `request_self_verification`; a second signed session receives,
  accepts, compares and completes it. Run before the label change.
- Live, on a physical Mac against a real homeserver with the dev bundle:
  before FluffyChat was signed the log showed `sessions=2 targets=1` and only
  the other Twayblade session was prompted; after unlocking FluffyChat with the
  recovery key the log showed `targets=2`, FluffyChat showed the request and the
  request was accepted.

## Not verified

- Linux and Windows.
- Element clients (same SDK rule, not exercised).
- The integration test was not rerun after the label change, which does not
  affect it.
- The waiting screen does not yet name sessions that will not receive the
  request.
