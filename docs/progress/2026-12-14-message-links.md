# Message links, copy actions, search Escape and refused previews

## Built

- **Bare links are clickable.** Message text was escaped character by
  character before reaching the markdown renderer, so `https://…` never
  became a link. Bare http(s) links now render as links in plain bodies
  (`model::plain_text`) and in the text of formatted (HTML) bodies
  (`model::rich_markdown`); text already inside a link is not linked again.
  Everything around a link is still escaped, and the destination is the
  percent-encoded URL, so message text cannot inject markup.
- **Copy actions.** The message menu's "Copy Link" copied the matrix.to
  permalink, which read as the link in the message. It now offers
  "Copy Link Address" (the first link in the message, when it has one) and
  "Copy Message Link" (the permalink).
- **Escape ends message search.** With results open and focus back in the
  title search field, Escape cleared the field but left the results panel
  open; it now closes the panel too.
- **Refused link previews.** A 403 from the homeserver's preview endpoint
  (its URL preview block lists) is now `LinkPreviewError::Refused`, and
  Settings › Chat shows a warning that the homeserver refused link previews.
  Preview requests, refusals (with HTTP status only), timeouts and empty
  replies are now diagnostics events; previously every failure was silent.

## Verified

- Compile, clippy and `cargo test --workspace --all-features`
  (`RUST_MIN_STACK=8388608`, as CI) on macOS.
- Offline UI tests: Escape from the search field closes the results panel
  (fails without the fix); the refused-preview warning appears only after a
  refusal. Unit tests for linkified plain and formatted text and the copied
  link.
- Live, physical Mac, debug build against a real Synapse 1.165 account:
  links in `#general` are clickable; every preview request was refused with
  403, which is how the refusal was found. The warning itself was not checked
  live.

## Not verified

- Linux and Windows (the report came from Windows; the causes are not
  platform-specific).
- A homeserver that allows previews, end to end, after this change.
