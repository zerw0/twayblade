# UI audit: shortcut hints, confirmations, attachment menu

Fixes from a read-through for behaviour that doesn't make sense, after the
picture-actions batch.

## Built

- **Shortcut hints per platform.** 21 tooltips and labels hard-coded macOS
  glyphs (`⌘N`, `⌥⌘I`, `⌃⌘F`, the `⌘K` badge in the title search, the
  interface-size hint in Settings), so Linux and Windows showed keys that
  don't exist there. They now come from the shortcut table through
  `shortcuts::hint` / `shortcuts::keys` / `shortcuts::chord`, written `⇧⌘N`
  on macOS and `Ctrl+Shift+N` elsewhere. The formatting bar's list buttons
  now show their shortcuts like the others, and Quote no longer shows a
  doubled Shift (`⇧⌘>`). Accessible names of the viewer and Back/Forward
  buttons no longer include the key glyphs.
- **One confirmation style for message actions.** End Poll used a system
  alert while Delete on a picture used a window dialog. Both now go through
  `ui::confirm_destructive` (Cancel and a destructive button), which leaves
  the open thread and panels alone; the management dialogs would close them.
  Leave Room gains a Cancel button beside Leave, as Sign Out has.
- **Attachment actions in the message menu.** Right-clicking a sent picture
  or file now offers Save… and Open…, the same as its buttons (disabled for
  sample data). A picture's caption can be copied with Copy Text.

## Verified

- fmt, clippy `-D warnings` and `cargo test --workspace --all-features` on
  macOS (291 app tests).
- `tooltip_chords_follow_the_platform`: the same chord renders as `⇧⌘N` on
  macOS and `Ctrl+Shift+N` on Linux and Windows.
- `ending_a_poll_asks_in_a_dialog`: End Poll opens a window dialog and Cancel
  closes it with the poll still open.
- `your_pictures_can_be_deleted_after_a_dialog` now also checks the menu's
  Save… and Open….

## Not verified

- Tooltips on Linux and Windows builds (only the rendering function is
  tested on macOS).
- Save… and Open… from the menu against a live homeserver.
