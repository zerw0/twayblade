# Account avatar preview and crop

## Behaviour

- Account settings show the current avatar (64 pt, the initials fallback when
  none is set) beside "Choose avatar…" and "Remove avatar". "Remove avatar" is
  disabled when there is no avatar.
- Choosing a picture opens it in an inline crop editor instead of uploading it
  straight away. The picture is decoded off the UI thread by
  `twayblade_core::profile::load_avatar_source`, with the same 8 MB / 4096 px /
  64 MB bounds as the upload, and shown from a preview of at most 1024 px.
- The editor frames a square crop in a round window. The picture moves by
  dragging, two-finger scrolling or the arrow keys (Shift for larger steps), and
  zooms with the slider, pinch or `+`/`-`. Zoom stops at 8× or when the frame
  covers 96 source pixels. Live previews show the result at 64, 40 and 24 pt,
  the sizes the app draws avatars. Escape cancels and Return saves.
- "Save avatar" sends `ProfileUpdate::Avatar { path, crop: Some(AvatarCrop) }`.
  Core crops in source pixels, rejects crops outside the picture, scales the
  result to at most 512 px and uploads it as PNG. `crop: None` keeps the old
  whole-picture upload, now also bounded to 512 px.
- Switching accounts closes the editor and releases its picture.
- `--preview-avatar-crop <picture>` opens the editor in offline previews.

## Verified

- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`.
- Unit tests: core crop bounds, rejection of crops outside the picture, size
  limits and source/preview dimensions; app crop geometry (initial centring,
  zoom about the centre, clamping after pans and zoom-out, zoom limits, rounded
  crops staying inside odd-sized pictures).
- Offline preview captures on macOS of the resting state and the editor, light
  and dark (`--preview-showcase --preview-settings account --preview-avatar-crop`).

## Gaps

- Not yet exercised against a live homeserver: the crop-and-upload path is
  covered by unit tests, and the existing isolated integration test still
  uploads with `crop: None`.
- Drag, pinch and keyboard handling were not driven interactively in this
  change; only rendering was captured.
- EXIF orientation is not applied, so a rotated camera JPEG appears as stored
  (unchanged from before).
- Linux and Windows not checked.
