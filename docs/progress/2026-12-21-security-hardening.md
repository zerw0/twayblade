# Security hardening

Fixes from a review of the whole repository. Attachment names, Windows
Mark-of-the-Web, opening program files and link previews are covered by #276 and
left alone here.

## Changed

- **Matrix SDK 0.20.1** (from 0.19.1), which fixes published encryption
  advisories. `serde_json`, `url`, `heapless`, `curve25519-dalek` and
  `libsqlite3-sys` move to fixed versions too.
- **Formatted messages.** Code containing a carriage return, or `|` inside a
  table cell, no longer turns the rest of the message into live formatting. That
  also bypassed the nesting limit and could crash the app.
- **Trust marks.** In encrypted rooms a message shows a warning icon when it was
  sent without encryption, its sender's verified identity changed, its keys
  belong to someone else, or it came from an unverified or unknown device.
  Messages whose key came from backup get a quiet icon on hover. The reason is
  in the tooltip and the screen-reader label. People who were never verified are
  not flagged.
- **Calls.** A call member can't direct this client to a loopback or private
  address, unless the user's own homeserver advertises it. The call service's
  reply is limited to 64 KiB.
- **Media.** Automatic previews and voice messages are refused before download
  when the sender declares more than 64 MiB.
- **macOS release bundles** use the hardened runtime, with only the microphone
  and camera entitlements.
- **CI.** Actions are pinned to commits. libwebrtc is checked against a pinned
  SHA-256 (`scripts/fetch-webrtc.py`). The macOS binary is built in one job and
  signed in another that compiles nothing. Release tags don't use the Cargo
  cache. Releases get a GitHub build attestation. `cargo-deny` checks advisories
  daily and when dependencies change.
- `SECURITY.md` says how to report a vulnerability.

## Verified

On an Apple silicon Mac, with Rust 1.99.1 and without Nix:

- Compile and lint: `cargo fmt --check`; Clippy for the workspace, all targets
  and features, with warnings denied.
- Offline tests: 435 passed. The Markdown tests parse the output with the same
  parser the text view uses. Script tests and `cargo-deny` pass.
- Release build linked against the checksum-verified libwebrtc, then packaged
  with `macos/build.sh --release --no-build`, signed ad hoc. The offline preview
  runs. An injected library loads into an unhardened copy and not into the
  bundle.
- Trust marks were looked at in offline captures: Bubbles (partly visible) and
  IRC in dark, Minimal in light.

## Not verified

- **No live homeserver.** The 41 ignored tests did not run, so sync, sending,
  encryption, key backup, threads and calls are untested against SDK 0.20.1.
- **Upgrading existing data.** Opening a 0.19.1 store with 0.20.1 was not tried,
  and going back afterwards may not work.
- Trust marks on real messages; the mapping is only unit-tested.
- Microphone, camera, screen sharing and Keychain in a hardened bundle signed
  with the release identity.
- The release workflow, which only runs from `main` and tags.
- Linux, Windows and the Nix build.

## Still open

- **Updates have no signature the app checks.** That needs a release key, see
  [UPDATES.md](../architecture/UPDATES.md). The attestation helps only people who
  check it by hand.
- **Messages and call keys still go to unverified devices**, the SDK default.
  Restricting that can stop people from reading messages, so it needs a decision.
- **A call member can still choose the call server** by claiming to have joined
  first. That server receives an OpenID token, which proves who the user is but
  gives no access to the account. Element Call picks the server the same way;
  using the homeserver's timestamps instead would split calls between clients.
  A host name that resolves to a private address is not caught either.
- **A sender who understates a file's size** is only caught after the download.
  The SDK has no download limit.
- Release tags aren't protected by a repository rule.
