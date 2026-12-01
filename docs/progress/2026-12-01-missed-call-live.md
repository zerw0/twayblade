# Missed call from a real ring (#99)

#99 phase 2 had one acceptance gap: a missed call from a real ring. Missed-call
detection (`missed_calls` in `crates/app/src/backend/calls.rs`) is pure and
unit-tested. It counts a ring as missed when it leaves the core
`call_activity` inbox without being answered, declined or dismissed here. What
had never been checked against a real peer was that a ring leaves the inbox
when the caller hangs up.

`native_matrixrtc_ring_ends_when_the_caller_hangs_up`
(`crates/core/src/calls/native_integration.rs`) covers it:

- An Element Call 0.28.2 peer joins a DM, which rings the native account.
- The ring arrives through SDK sync.
- The peer hangs up with its real Leave control, through the new `hangup`
  command in `tests/integration/browser/peer.mjs`.
- The test asserts that the ring leaves the inbox before its lifetime expires,
  so the caller leaving ended it, not expiry.

Verification on a physical Mac with local Synapse, LiveKit and Element Call
(`MATRIX_TEST_CALL_FILTER=native_matrixrtc_ring_ends_when run.sh call`):

- The new test passed 4 of 4 runs. Each time the ring ended about 90 s before
  its lifetime.
- `native_matrixrtc_ringing_element_host` still passes all four of its
  accept/decline cases with the peer change.

Not covered: the popover row itself from this live ring. The core test stops
at the inbox, and the app step is covered by the offline `missed_calls` tests.
The popover on the owner's live account and VoiceOver also remain open.
