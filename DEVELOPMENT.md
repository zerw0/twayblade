# Development

The primary frontend is **GPUI + GPUI Kit**, shared across macOS, Linux and
Windows, with Matrix services in Rust. macOS remains the primary UX platform.
See [PLAN.md](PLAN.md) and [acceptance evidence](docs/compatibility/STATUS.md).

## Get the source

Install Git and Rust using [rustup](https://rustup.rs/). The minimum is Rust 1.99,
the version that is built and tested.

```sh
rustup component add rustfmt clippy
git clone https://github.com/zerw0/twayblade.git
cd twayblade
git switch -c feature/my-feature origin/develop
```

The repository is public: anything pushed or written in a pull request can be
read by anyone. Report vulnerabilities as [SECURITY.md](SECURITY.md) describes.
Follow [AGENTS.md](AGENTS.md): use one branch per
feature, based on `develop` and merged back into it, and a separate worktree for
concurrent work. `develop` reaches `main` in release pull requests; only `main`
builds binaries. Keep Cargo.lock committed;
use `--locked`. The first GPUI build downloads and compiles many dependencies.
GPUI Kit is pinned to 0.9.1 with its matching GPUI snapshot. Cargo.lock also pins
the compatible Taffy/unicode-properties versions needed by Kit's test features.
Native calls also build the pinned LiveKit Rust bindings and download their
libwebrtc prebuilt. The build doesn't verify that download. To use a copy checked
against a pinned SHA-256, as CI does, run `python3 scripts/fetch-webrtc.py` first
and set the `LK_CUSTOM_WEBRTC` value it prints. Its build/license and the headless encrypted-media fixture
are documented in [CALLS.md](docs/architecture/CALLS.md). Physical call media on
macOS needs a later operator check; Linux/Windows call acceptance remains pending. Nix is optional and has a separate section below.

## macOS

Requirements: Rust/Cargo, Git, pkg-config, CMake and Apple developer tools. Existing
Homebrew users can install the auxiliary tools with `brew install pkg-config cmake`.
Check `xcode-select -p`; if tools are absent, use `xcode-select --install` or
install/select full Xcode. The current Kit runtime-shader configuration built and
ran with the installed Command Line Tools; other configurations may need Xcode.

Run from a logged-in graphical session:

```sh
cargo run --locked -p twayblade
```

Or build and launch an ad-hoc signed development app:

```sh
bash macos/build.sh --run
# Optimised build for everyday use (output in target/release/bundle):
bash macos/build.sh --release --run
```

Release bundles use the hardened runtime, so a debugger can't attach to them and
injected libraries are refused; use a debug build for that. Anything new that needs
an entitlement goes in `macos/entitlements.plist`.

Debug builds keep their own credentials and their own data and settings folder
(`Twayblade Development`, e.g. `~/Library/Application Support/Twayblade.Twayblade-Development`
on macOS), apart from release builds and the installed app, so sign in once per
build type. A `--release` bundle shares the installed app's accounts.

Output: `target/debug/bundle/Twayblade.app`. The script uses Cargo from the
current shell and resolves Apple signing tools in a clean environment, including
when invoked inside Nix/direnv. The bundle is for local development. Transitive
Nix library dependencies, clean-machine packaging, signing/notarization and
minimum macOS-version acceptance remain release work.

To reopen the existing bundle without rebuilding or signing it again:

```sh
open "target/debug/bundle/Twayblade.app"
```

The build helper reuses a running instance for a normal launch. Offline previews
launch separately.

Ad-hoc signatures change with every build, so macOS asks for Keychain access
again after each rebuild. Create a local signing identity once:

```sh
bash macos/create-dev-certificate.sh
```

It adds a self-signed "Twayblade Development" code-signing certificate to
your login keychain (it never leaves this Mac and is not valid for
distribution). `macos/build.sh` then signs with it automatically, or with
`TWAYBLADE_SIGN_IDENTITY` when set. Approve the first prompt with Always
Allow for this app's session item; later builds keep the same designated
requirement and stop prompting. Do not grant access to all applications.
Without the identity, the build falls back to ad-hoc signing and prints a hint.

A normal launch restores the saved Keychain session. A second instance refuses
to start. Use a dedicated test account for connected development. An unavailable keychain is an error; there is
no plaintext credential fallback.

## Linux

Install Rust and native compiler/display dependencies. The Ubuntu/Debian CI
baseline for the workspace is:

```sh
sudo apt-get update
sudo apt-get install -y build-essential pkg-config cmake libdbus-1-dev \
  libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libx11-dev \
  libxcursor-dev libxi-dev libxrandr-dev libgl1-mesa-dev libvulkan-dev \
  libfontconfig1-dev libfreetype6-dev libssl-dev libxcb1-dev libxkbfile-dev \
  libglib2.0-dev
cargo run --locked -p twayblade
```

The call media library (libwebrtc) bundles a libc++ that needs clang 21 or
later; Ubuntu 24.04 ships clang 18. Install clang 21 from
[apt.llvm.org](https://apt.llvm.org) (or your distribution) and build with
`CC=clang-21 CXX=clang++-21`.

Run from Wayland or X11 with usable graphics drivers and fonts. GPUI uses its
Linux graphics backend; this setup has not yet passed Linux native acceptance.
Preserve `WAYLAND_DISPLAY` or `DISPLAY`, `XDG_RUNTIME_DIR` and your desktop's
`DBUS_SESSION_BUS_ADDRESS`. Login requires an unlocked Secret Service provider;
a private/headless DBus bus alone does not provide one. Do not run the app with sudo.

Use equivalent packages on other distributions. On NixOS, configure the host
session, graphics drivers and keyring in the system configuration. Build success
does not establish rendering, keyring or media acceptance on X11/Wayland.

## Windows

Install Git for Windows, Rust via rustup with the MSVC target matching your
machine, and Visual Studio 2022 Build Tools with **Desktop development with C++**,
the Windows SDK and CMake tools. Use a current graphics driver compatible with
GPUI's Windows backend.

From PowerShell in the checkout:

```powershell
rustup component add rustfmt clippy
cargo run --locked -p twayblade
```

`.cargo/config.toml` links the static MSVC runtime (`+crt-static`), which the
prebuilt call-media library (libwebrtc) requires. A `RUSTFLAGS` environment
variable replaces that setting, so include `-C target-feature=+crt-static` if
you set one.

Windows uses the configured Credential Manager backend, with no plaintext
fallback. Windows native execution, input, notifications, media and packaging
acceptance remain pending. All three platforms now use the same GPUI source.

## Offline previews

These modes skip the credential store, login and synchronization. Samples are
labeled offline; sending and account operations are disabled. You can type local
drafts, switch rooms and open sample profiles.

```sh
cargo run --locked -p twayblade -- --preview
cargo run --locked -p twayblade -- --preview-home
cargo run --locked -p twayblade -- --preview-profile
cargo run --locked -p twayblade -- --preview-details
cargo run --locked -p twayblade -- --preview-signin
cargo run --locked -p twayblade -- --preview-thread
cargo run --locked -p twayblade -- --preview-settings notifications
cargo run --locked -p twayblade -- --preview-notification
cargo run --locked -p twayblade -- --preview-directory
cargo run --locked -p twayblade -- --preview-invites
cargo run --locked -p twayblade -- --preview-viewer
cargo run --locked -p twayblade -- --preview-subspaces
cargo run --locked -p twayblade -- --preview-large
cargo run --locked -p twayblade -- --preview-verify-start
```

`--preview-notification --preview-no-message-preview` shows the private “New message”
sample. These modes send no native notification and request no permission. Native
macOS delivery requires the release `.app`; use `bash macos/build.sh --release --run`.

`--preview-large` supplies 10,000 sample messages to Kit's virtual message
scroller. It is a smoke fixture, not a measured performance guarantee.

To capture only the app's rendered content and exit:

```sh
cargo run --locked -p twayblade --features capture -- \
  --preview --capture /tmp/matrix-gpui.png
```

The `capture` feature enables Kit's test/render support; it requires additional
build dependencies. Captures require an offline preview and are rejected for
normal sessions. Keep captures outside commits. On macOS, the build helper enables
capture support automatically when passed `--capture`:

```sh
bash macos/build.sh --run --preview --capture /tmp/matrix-gpui.png
```

## Diagnostics

Logging is **off by default**. Start the app from a terminal with an opt-in
tracing filter (quit an existing instance first):

```sh
TWAYBLADE_LOG=1 cargo run --locked -p twayblade
# With the project's pinned shell:
TWAYBLADE_LOG=1 nix develop --command cargo run --locked -p twayblade
# A narrower filter; SDK store-lock spans include acquisition and completion:
TWAYBLADE_LOG='off,twayblade_core=debug,matrix_sdk::event_cache=trace,matrix_sdk_common::cross_process_lock=debug,matrix_sdk_sqlite=info' cargo run --locked -p twayblade
```

`1` enables our crates at debug, `matrix_sdk`, `matrix_sdk_ui`,
`matrix_sdk_base`, `matrix_sdk_sqlite` and cross-process-lock spans at info.
The filter changes verbosity, never the privacy policy. Invalid filters or log
initialization failures leave logging disabled and print only a generic warning.
This does not enable reqwest/HTTP wire logs.

Files are in `~/Library/Logs/Twayblade/` on macOS,
`$XDG_STATE_HOME/Twayblade/logs/` on Linux (default
`~/.local/state/Twayblade/logs/`), or
`%LOCALAPPDATA%\Twayblade\logs\` on Windows. `diagnostics.log` rotates through
`diagnostics.1.log`–`diagnostics.3.log`: four files, at most 2 MiB each (8 MiB
in total), plus an empty `.diagnostics.lock` file preventing concurrent writers
from racing rotation. A second writer leaves its logging disabled. On Unix the directory is private (0700) and files are 0600. Rotation
closes the file before renaming, including on Windows. Windows/Linux runtime
acceptance remains separate from the macOS checks.

The formatter writes static span names/targets, start/end times, parent/span
IDs and allowlisted numeric/boolean counters. It deliberately omits **all**
free text, string/Debug/error fields, request/response payloads, URLs, room/user
IDs and unknown fields. This is stronger than just redacting `body`,
`formatted_body`, `token` and `password`: SDK warnings can embed content in
`message` or `error`. Even a trace filter cannot bypass this policy. No access
or refresh tokens, recovery keys, message bodies or authentication callback
URLs should appear. Raw SDK errors are not formatted. The log is intended to
answer *where and how long*, rather than preserve server error text.

For a stuck room, locate `room_open` by its selection `generation` and
`attempt`, then follow span/parent IDs through `event_cache_for_room`,
`encryption_state_fetch`, `timeline_build` and `timeline_subscribe`. Each stage
records `elapsed_ms` and `cancelled` when it completes or is dropped. An open
SDK `read`, `write` or `spin_lock` child span identifies an in-progress store
lock acquisition; a completed `spin_lock` distinguishes acquisition from later
storage work. `room_open_retry` records timeout versus returned error and the
retry delay; `first_snapshot` records readiness. Background SDK task spans may
have independent roots. There is no claim that a crypto-lease heartbeat alone
identifies the cause of a room-open wait.

The 15-second open budget and base 1–30-second backoff remain; parsed Matrix
rate-limit retry-after hints can extend that delay. SDK HTTP requests
that use the client default make one attempt (SDK default 30-second timeout),
so transient 5xx/rate-limit responses return control to the app rather than
sleeping invisibly in the SDK for up to 15 minutes. A stalled response is cut
off by the 15-second open budget.
SDK operations that explicitly supply a request configuration, such as sliding
sync (long polling) or member fetching, retain their own limits. Unknown room
encryption state is fetched through the SDK before timeline construction;
a fetch failure leaves the room retrying, without assuming it is unencrypted.

Sync lifecycle events (for a room list that stops updating after sleep, a
network change, a token refresh or a restart). The event name carries the
reason; only counts and flags are written (`rooms`, `failures`, `delay_ms`,
`active`, `empty`, `status`: 0 connecting, 1 syncing, 2 connected, 3 offline,
4 failed, 5 stopped):

- `sync_state_running` / `sync_state_offline`: the SDK sync service changed state.
- `sync_restart_scheduled_error|idle|terminated`, then `sync_restart`: the
  service stopped and a restart is waiting out its backoff.
- `session_state_active|soft_logged_out|hard_logged_out`: login state changes.
- `room_stream_end_*` (`room_updates_closed`, `session_inactive`,
  `selection_closed`, `subscriptions_closed`, `sync_state_closed`,
  `room_list_closed`): why the room list stream ended. `room_stream_task_end`
  and `room_stream_restart` show the backend noticing and starting it again.
- `rooms_snapshot`: room count and status when either changes.
- `ui_window_active`: the window gained or lost focus (a wake from sleep shows
  up here) with the room count the UI holds; `ui_room_state` adds `rooms` and
  `empty` (timeline has no items).

Remove `TWAYBLADE_LOG` from the environment to disable logging. Log files are not
automatically uploaded. Isolated reproduction commands and their limitations
are in [the integration guide](tests/integration/README.md).

## Checks

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace --all-features
cargo build --locked -p twayblade
```

GPUI interaction tests run through Kit's headless test windows: actual buttons,
text input, emoji/accent text, room switching, draft restoration and profile
open/close. They do not establish VoiceOver/IME or physical platform acceptance.
CI is defined in `.github/workflows/check.yml`; inspect its actual results before
claiming it passed. Use `--offline` only after dependencies are cached.

`target/` grows with every dependency update and feature combination. To keep
it bounded, run cargo through `scripts/cargo-pruned` (needs Python 3), for
example `scripts/cargo-pruned build --locked -p twayblade`. For each distinct
command it keeps the latest build and removes superseded hashed artifacts under
`target/<profile>/{deps,build,.fingerprint,incremental}`. Shared dependencies
remain cached. Add `--dry-run` to list what would go. The macOS helper uses this
cleanup after each successful build and requires Python 3; failed builds do not
trigger cleanup.

## Isolated Matrix integration tests

With a **local** Docker engine and Compose running:

```sh
bash tests/integration/run.sh
```

See the [integration guide](tests/integration/README.md) for generated accounts,
loopback TLS, reproduction and exact limits. This test never accesses the normal
application credential entry. It checks core services and SDK store reopening;
it does not prove live GPUI login/restoration or Element interoperability.

## Optional Nix environment — macOS and Linux

The pinned shell supplies Rust, rustfmt, Clippy, pkg-config, CMake, Python,
Node.js and OpenSSL (the latter two support the isolated browser call peer),
plus Linux display, font and DBus inputs. Keep flake.lock committed.

```sh
nix develop
cargo run --locked -p twayblade
# macOS development bundle, in the same shell:
bash macos/build.sh --run
```

Without an interactive shell:

```sh
nix develop --command cargo test --locked --workspace --all-features
nix develop --command cargo run --locked -p twayblade -- --preview
```

Optional direnv: inspect `.envrc`, enable your existing direnv/nix-direnv setup,
then run `direnv allow`. It contains only `use flake`. Nix packages do not configure
the host GPU, desktop, user DBus session or keyring; non-NixOS graphics integration
may need host-specific setup. Apple signing tools are isolated from Nix SDK settings.

### Nix package and overlay

The flake exports `packages.<system>.default` (also `twayblade`),
`apps.<system>.default` and `overlays.default`. Supported Nix systems are
`aarch64-darwin`, `x86_64-linux` and `aarch64-linux`. The pinned Nixpkgs 26.11
rejects `x86_64-darwin`; Intel macOS uses the standard Rust setup above, not a
claimed Nix package or shell. Windows likewise uses its standard toolchain.

From the checkout, inside the development shell:

```sh
nix flake check --no-build --all-systems
nix build .#default
nix run .#default -- --preview   # offline sample data
```

`nix build` produces a release binary without installing it into your profile.
On macOS the output includes `Applications/Twayblade.app`, bundle permission
descriptions and a `bin/twayblade` link; Linux includes a launcher and runtime
library wrapper. This is a locally built Nix package, not a Developer ID-signed
or notarized distribution. Packaging alone does not establish call permissions,
notifications, session restoration or graphics/media acceptance on a machine.

The package builds offline from `Cargo.lock`, with crate checksums enforced by
Nix. LiveKit's prebuilt WebRTC `webrtc-a545de4` archive is a separate SHA-256-pinned
input (`nix/webrtc-sources.nix`), supplied through `LK_CUSTOM_WEBRTC`; the Rust
build does not download it. This does not build WebRTC itself from source.
The existing GPUI Kit runtime-shader feature avoids an undeclared Xcode Metal
compiler step. Linux package builds and shells use clang 21 for WebRTC's pinned
libc++ headers. The app and full WebRTC notices are installed with the package.
Only Cargo inputs, `.cargo`, crates, scripts, the development bundle metadata,
vendored patches and licenses enter the application source hash; editing the
plan or development docs does not require recompiling the app.

After the packaging change is available on the chosen Git revision, install a
profile package explicitly with `nix profile install github:zerw0/twayblade`.
For NixOS or nix-darwin, add the input and overlay to your existing configuration:

```nix
inputs.twayblade.url = "github:zerw0/twayblade";

# In the NixOS/nix-darwin module, with inputs in scope:
nixpkgs.overlays = [ inputs.twayblade.overlays.default ];
environment.systemPackages = [ pkgs.twayblade ];
```

Package outputs use the committed Nixpkgs lock. An overlay uses its caller's
Nixpkgs and needs Rust 1.99 or newer, and LLVM 21 on Linux. Configure the host's
GPU, desktop, DBus, keyring and permissions separately. No profile or system
configuration is changed by building the package. Keep `Cargo.lock`,
`flake.lock` and the WebRTC archive hashes together when updating dependencies.

## AI design tooling

UI work uses the user-requested [UI/UX Pro Max skill](https://github.com/nextlevelbuilder/ui-ux-pro-max-skill)
and GPUI Kit's component/coding/design guides. The selected skill revision is
recorded in AGENTS.md. Install it repo-locally with your agent's skill installer at
`.agents/skills/ui-ux-pro-max`; its canonical upstream path is
`.claude/skills/ui-ux-pro-max`. The local copy and AI tool state are ignored.
Python 3 is needed only for its local design searches, not to run the application.
There is no GPUI stack preset: use relevant UX/style domains and verify actual
GPUI Kit APIs. Do not apply web landing-page output to the desktop app.

## Local state and troubleshooting

The app uses credential service `twayblade.development`, account
`active-session-v1`. SDK stores live under ProjectDirs
`("", "Twayblade", "Twayblade")` in `sessions/<UUID>`, next to the
`instance.lock` file. The session and store passphrase stay in the OS credential
store; passwords are not saved. Logout revokes the device, then removes the
credential record and its store. Revoked-session recovery remains incomplete.

`.gitignore` excludes local credentials, SDK databases, test state, build outputs,
AI folders and installed skills. AGENTS.md, PLAN.md and product docs remain tracked.
Before publication, inspect staged changes and run a secret scanner.

- **Cargo build lock:** let the other build finish; do not remove lockfiles or
  kill unrelated processes.
- **Dependency fetch failure:** restore network access and retry; offline mode
  cannot replace the initial fetch.
- **Keychain/Secret Service unavailable:** unlock the correct desktop keyring and
  run as the same user. Offline previews are independent of credentials.
- **Empty Home:** rooms belonging to spaces appear only in those spaces. Initial
  membership loading also holds Home empty.
- **Missing history:** native sliding sync is required; no legacy fallback exists.
- **Unable to decrypt:** verification/recovery UI is pending. Preserve device
  keys and state; re-login or store deletion is not a recovery procedure.

## Space channels (development)

Select a space where you can add rooms, choose **+**, and enter a name. The
current space is used automatically. Turn on **Voice channel** to create a voice
channel; otherwise it creates a text channel. Enabled switches use the accent
color. Voice-channel encryption is mandatory, so it has no separate toggle. Voice channels offer **Join voice**
and reuse the current native call controls, without text chat or ringing.
Home holds DMs and received conversations outside your spaces. A DM started from
a member's profile opens in Home.

This is initial channel wiring. Voice channels require the same MatrixRTC/LiveKit
server support and media encryption as native calls. Actual two-device voice
channel operation and Element interoperability have not been accepted yet.

## Subspace navigation

The far-left rail lists top-level spaces. Inside a selected space, joined
subspaces appear in the conversation list with their own avatars and disclosure
arrows. Expand them to see their rooms and nested subspaces; collapsing a group
keeps the open conversation selected. Right-click a subspace to browse or leave
it. Search still finds conversations across spaces. An orphaned joined subspace
remains available in the rail.

`--preview-subspaces` shows this arrangement with explicitly offline sample data.

To create a subspace, select its parent space, choose **+**, enter a name and
turn on **Subspace**, then choose **Create Subspace**. Subspace and Voice channel
are mutually exclusive. Subspaces have no message-encryption toggle: they are
containers, while encryption is configured on their text or voice channels.
The new subspace allows members of its parent to join and appears through sync.
