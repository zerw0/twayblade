# Security review fixes

A review of authentication, credential storage, the updater, calls, logging,
notifications, media decoding, link handling, packaging and CI. Most of it
held up; three issues were fixed here.

## Built

- **Link previews fail closed.** The preview gate treated a room as
  unencrypted unless the SDK had *confirmed* `m.room.encryption`. While a
  room's encryption state was still unknown (before sliding sync delivered
  it), links from end-to-end encrypted messages could be sent to the
  homeserver's preview endpoint even with "Also in encrypted rooms" off.
  `RoomSummary` now carries `unencrypted` (true only when the SDK confirms no
  encryption), and previews require it unless the person opted in.
- **Filenames cannot disguise their type.** `sanitize_filename` now replaces
  bidirectional overrides and invisible characters (U+202E and friends), so
  `invoice\u{202E}fdp.exe` can no longer appear as "invoiceexe.pdf". The
  timeline shows the sanitized name, the same name the save dialog offers.
- **"Open" never launches programs.** Opening a saved attachment (or a viewer
  image) whose saved name is a program, script, shortcut, installer or disk
  image, or has no extension, reveals it in its folder with a short notice
  instead of handing it to the OS. Saved attachments get the Windows Mark of
  the Web (`Zone.Identifier`, internet zone), so SmartScreen and Office
  Protected View check them; macOS already quarantines them through
  `LSFileQuarantineEnabled`.

## Verified

- `cargo fmt --check`, `cargo clippy --workspace --all-targets --all-features
  -D warnings` and `cargo test --workspace --all-features`
  (`RUST_MIN_STACK=8388608`) on macOS, with the standard 1.99 toolchain.
- Unit tests: bidi/invisible characters are removed from filenames; program
  types (case, trailing dots, no extension) are recognised and documents are
  not; the Mark of the Web content names the internet zone.
- Offline UI test: previews are refused for unknown-state, encrypted and
  unlisted rooms, and allowed for confirmed-unencrypted rooms or with the
  opt-in.

## Not verified

- Windows: the Mark of the Web write and its SmartScreen prompt (a
  Windows-only test is included but has not run).
- Live homeserver: that previews appear once a room's encryption state
  arrives (they stay off until the room list reports it).
- Physical Mac/Linux check of the reveal-instead-of-open behaviour.

## Reviewed, not changed

- macOS builds are signed without the hardened runtime, so a local process
  running as the same user can inject a library (`DYLD_INSERT_LIBRARIES`) and
  read the Keychain session as Twayblade. Enabling `--options runtime` needs
  camera and microphone entitlements and a physical call check.
- GitHub Actions are pinned by tag, not commit SHA, including the release job
  that has `contents: write`.
- Updates are checked against `SHA256SUMS` from the same release, which
  catches corruption but not a compromised release (documented in
  `updates/download.rs`); a detached signature would close that.
- The call focus (and the OpenID token sent to it) comes from the oldest call
  member's state event, as MatrixRTC and Element Call specify; it is limited
  to HTTPS, no redirects and `wss` media.
