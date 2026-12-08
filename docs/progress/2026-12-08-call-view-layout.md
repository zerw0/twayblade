# Call view layout, settings menu, voice ring; in-call errors; pasted screenshots

Issues: #263 (call view), #264 (silent in-call failures), #265 (screen share
won't restart, still open), #266 (pasted screenshots).

## Built

- **Full-screen fit.** The stage converted window pixels to layout points with
  only the Settings size and missed the 1.2 base scale, so it planned for 20%
  more room than it had and the tile strip ran under the floating controls.
  It now uses `theme::ui_scale()`. Notices and the screen picker float over the
  top of the stage in full screen instead of after a full-height column.
- **One settings button.** The bar is Mute, Camera, Share, Call Settings and
  Leave. The settings menu holds Follow the Speaker (with two or more others),
  Full Screen / Exit Full Screen, and Microphone, Speaker and Camera submenus.
- **Layout that fills the space** (`ui/call_layout.rs`, pure and tested). The
  tile area measures itself each layout and every size follows from it:
  - gallery: equal 16:9 tiles, as large as fit (no 560-point cap);
  - spotlight (a focused person, a shared screen, the followed speaker): a
    rail of everyone else beside it on stages at least 1.6× wider than tall
    (Element Call, Jitsi), under it otherwise; the rail scales with the area
    and scrolls when full;
  - one other person: they fill the stage and you are a picture-in-picture in
    their tile's bottom-right corner (FaceTime, Element Call, Discord);
  - avatars of people without video scale with the tile and stay clear of the
    name label in small tiles.
- **Resizable call.** A divider between the call and the chat drags the call's
  height (saved in preferences as `calls.stage_height`); double-click resets it.
  The height is clamped to leave the composer and some chat.
- **Voice activity.** A green ring (the "online" green) with a soft inner glow
  on whoever talks; with the camera off the avatar gets a glowing ring. Fades
  in 150–250 ms; instant with Reduce Motion.
- **Rounded video.** GPUI clips children to a plain rectangle, so a filling
  camera picture showed square corners past the rounded tile. Pictures are now
  drawn with the tile's corner radius: a camera of the tile's shape (within 3%)
  fills it exactly; another shape (a portrait phone) is letterboxed. No
  per-frame copy.
- **In-call failures are shown.** A failed control (camera, share, device) or
  a share that stops on its own adds `CallEvent::ControlFailed`, shown in the
  call's warning notice. Before, `CallState.error` was only shown after the
  call ended, so a failing button seemed to do nothing.
- **Pasted screenshots.** Vendored GPUI pasteboard patch: when the listed file
  paths no longer exist (a macOS screenshot thumbnail's temporary file), the
  image data on the pasteboard is used. Pasted TIFF/BMP images become PNG and
  pasted images are named after their real type.

## Verified

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`,
  `cargo test --workspace --all-features` (281 app tests).
- New offline UI tests: follow speaker through the menu, tiles above the
  full-screen controls at 100% and 150%, divider drag and double-click reset,
  one-to-one picture-in-picture placement; unit tests for the grid, spotlight
  rail side, picture-in-picture size, stage height clamp, avatar size, camera
  fit and pasted image conversion.
- Offline captures (`--features capture`) of the gallery, video grid, screen
  share with side rail, full screen, one-to-one (`--preview-call-direct`) and
  the voice ring, checked by eye.
- Live: `native_matrixrtc_audio_and_video` against the local Synapse/LiveKit
  fixture now shares, stops and shares again; the second share is received
  and decrypted.

## Not verified

- A real call on a physical Mac with the new layout, divider and ring.
- #265: sharing again / camera after a share on macOS. Not reproduced with
  generated media, so the cause is likely macOS capture (ScreenCaptureKit
  picker or capture thread); the new notice should name the failing step.
- The pasteboard fallback with a real screenshot thumbnail.
- The tests run at base scale 1, so they cannot reproduce the original
  base-scale bug; that fix was checked by reading and captures.
- Linux and Windows.
