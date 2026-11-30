# Simpler device verification

Verifying a new device previously meant picking one of your other devices from
a list of "Verify with …" buttons, with the recovery key as a separate button
that opened its own screen. Settings › Security now offers two choices
instead.

Core (`crates/core/src/security.rs`): `Security::request_self_verification`
sends one SAS request to the account's own identity. The SDK delivers it as a
to-device message to every other E2EE-capable device of the account, and
whichever device accepts continues the flow. The per-device
`request_verification` stays for the integration tests. The app's
`SecurityAction::Request(device)` became `SecurityAction::VerifySelf`.

Frontend (`crates/app/src/ui/security.rs`):

- An unverified device shows **Verify this device** with one grouped list:
  **Use another device** (shown when the account has another device and a
  cross-signing identity) and **Use recovery key** (shown when a backup
  exists). Each row is one keyboard-focusable button with an accessibility
  label that includes the description.
- While a request is in flight the choices give way to one card that says what
  to do next: "Check your other device", the emojis with **They Match** /
  **They Don't Match**, then "Almost done" and "Device verified". Waiting
  states offer **Use Recovery Key Instead**, which cancels the request and
  opens key entry. Incoming requests show **Accept** and **Decline**. When a
  flow is cancelled, the choices come back with a note saying it didn't
  finish.
- Recovery key entry submits on Return, and its **Verify** button is the
  primary action next to **Back**.
- The toolbar notice button reads **Verify…** when this device is unverified.
- Verification of another person still uses the same card, with wording
  about that person.

Previews: `--preview-verify-start` shows the choices with a sample second
device. `--preview-verify` and `--preview-recovery` show the emoji step and
key entry. In preview, **Use another device** moves to the waiting card.

Validation in the pinned Nix shell:

- `cargo fmt --all -- --check` passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  passed.
- `cargo test -p twayblade --features capture` (with `RUST_MIN_STACK` as in
  CI) passed. This includes a new test that requests from all devices and then
  switches to the recovery key.
- Offline captures of the choices, emoji and recovery screens were reviewed.

Not yet checked: verifying against a live homeserver, with Element or a
second Twayblade receiving the all-devices request. Also unchecked: the
physical Mac, Linux and Windows machines.
