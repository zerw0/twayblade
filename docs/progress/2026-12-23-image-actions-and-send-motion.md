# Picture actions, viewer full screen, Spotlight Escape, send motion

## Built

- **Hover bar clear of pictures.** A picture without caption or quote has no
  bubble, so in the bubble style its hover bar (reaction, reply, thread) was
  placed like a full-width row's: over the picture's top corner, on top of
  its own Save and Open buttons. In the bubble style the bar now sits beside
  the picture, as it does beside a bubble.
- **Upload status readable on bare pictures.** The status under an outgoing
  picture ("Uploading · 40%", "Waiting to upload…", Cancel upload) used the
  accent bubble's foreground, which a bare picture doesn't have; on the
  window background it was barely readable. It now uses the normal text
  colours when there's no accent fill.
- **Delete for pictures and files.** Delete… only appeared for messages that
  can be edited (text), so your pictures, files, voice messages and stickers
  could not be deleted. `MessageRow` gains `deletable` (our own sent message
  of any kind, not already deleted) and `Conversation::delete` accepts it.
  Text still deletes by emptying it in the composer; other messages ask in a
  dialog ("Delete this message for everyone?", Delete / Cancel). A failed
  delete shows in the status line.
- **Viewer full screen.** The viewer's corner-brackets button was Fit to
  Window (zoom back to 100%), which looked like full screen and did nothing
  visible on an unzoomed picture. Fit now has its own icon and is disabled
  while the picture is already fitted. A new Full Screen button (⌃⌘F, F11
  elsewhere, also in the Image menu) puts the window in full screen, and
  closing the viewer leaves full screen again if the viewer entered it.
- **Escape closes Spotlight.** Escape closed the panel and cleared the
  search field, but clearing the field fires a change event, and every
  change reopened the panel. A change now opens it only while the field has
  focus.
- **Send motion.** A message you send rises into place from the composer and
  fades in (200 ms ease-out), once. Only messages that appear while still
  sending, in the room or thread already open, are marked, and the mark
  clears after the motion, so scrolling back to them doesn't replay it. None
  under Reduce Motion.

## Verified

- fmt, clippy and `cargo test --workspace --all-features` on macOS.
- `escape_closes_the_search_panel_with_or_without_a_query` fails without the
  focus check (panel stays open) and passes with it.
- `your_pictures_can_be_deleted_after_a_dialog`: the hover bar doesn't
  overlap a bare outgoing picture (fails with the old placement), the menu
  offers Delete… without Edit, and the dialog deletes it (preview data).
- Offline capture of the viewer toolbar: Zoom out, Fit (disabled), Zoom in,
  Full Screen, Close.

## Not verified

- Deleting a picture against a live homeserver (`Conversation::delete` with
  a media event).
- The send motion and the viewer's full-screen toggle on a physical Mac (UI
  tests skip animations).
- The upload status colour on a live upload; the cause was found by reading
  the code, not confirmed against the reported screenshot.
- Linux and Windows.
