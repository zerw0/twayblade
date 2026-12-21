# LiveKit WebRTC playback gain patch

Sources: crates.io libwebrtc 0.4.0 and webrtc-sys 0.3.53 (Apache-2.0;
upstream notices retained). Cargo patches keep the existing locked versions.

The only functional changes expose `RtcAudioTrack::set_playback_volume(f64)`
through CXX to WebRTC `AudioTrackInterface::SetVolume`. The bridge rejects
nonfinite values and values outside 0–2. It controls the remote source playout
gain, never publication mute or microphone gain. Twayblade applies it only to
remote tracks. No codec, encryption or transport changes.

Remove both patches when the upstream Rust SDK exposes remote playback gain.

# GPUI Kit menu size patch

Source: crates.io gpui-component 0.9.1 (Apache-2.0; upstream notice kept),
without its integration tests. Cargo patches keep the locked version.

The only changes are in `src/menu/popup_menu.rs` (marked "Twayblade patch"):
menu items use the body text size (1 rem, 13 pt in Twayblade) on 1.75 rem
rows, and their icons are `small` instead of `xsmall`. Upstream used
`text_sm` on 1.625 rem rows, which read at about 11 pt (#149).

Remove the patch when GPUI Kit offers a menu text size option.

# GPUI macOS VoiceOver focus patch

Source: crates.io gpui-pre-macos 0.3.12 (Zed's `gpui_macos`, Apache-2.0;
upstream notice kept). Cargo patches keep the locked version.

This change is in `src/window.rs` `a11y_init` (marked "Twayblade
patch"): the AccessKit adapter subclasses GPUI's own view
(`SubclassingAdapter::new(native_view)`) instead of the window's content
view (`for_window`). GPUI's view is a subview of the content view and the
first responder; AppKit asks the first responder for the focused element, so
`AXFocusedUIElement` stayed the window and VoiceOver did not follow keyboard
focus, although each node's `AXFocused` was right (#166).

Remove the patch when upstream GPUI attaches the adapter to its view
(https://github.com/zed-industries/zed/issues/66691).

# GPUI macOS window button position patch

Another change in the same crate, in `src/window.rs` where the traffic light
buttons are placed (marked "Twayblade:"): the title bar container keeps the
height of the classic 14 pt buttons, and the buttons are centred in it at
whatever size AppKit draws them (larger with a toolbar on macOS 26). Upstream
derives the height from the drawn button and pins the buttons to the top.

Remove the patch when upstream GPUI centres the buttons itself.

# GPUI macOS stale pasted screenshot patch

Second change in the same crate, in `src/pasteboard.rs` `read` (marked
"Twayblade patch"): when the pasteboard lists file paths and none of them
exist, the image data on the pasteboard is returned instead. A screenshot
copied from the macOS floating thumbnail lists a temporary file that macOS
deletes when the thumbnail goes away, so pasting it later failed with "This
file could not be read" although the image was still on the pasteboard.
Paths that exist are returned exactly as before.

Remove the patch when upstream GPUI falls back to image data for stale paths.
