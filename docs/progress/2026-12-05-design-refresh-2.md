# Design refresh, part 2: sidebar, timeline navigation, loading, notices

Follows `2026-12-05-design-refresh.md`.

## What changed

- **Title-bar search no longer filters the sidebar.** The search panel lists
  matching conversations itself (`ui/spotlight.rs`), so the sidebar keeps the
  current space's rooms instead of switching to "All conversations · No
  conversations match your search".
- **Minimal rows show which message the toolbar acts on:** while a message
  is hovered or holds keyboard focus, a faint fill (secondary at 50%,
  6 pt past the text, 6 pt radius) sits beneath it. IRC lines keep their
  own hover fill; Bubbles has the bubble.
- **Floating day pill and "N new":** while scrolled up, the day of the
  top row floats over the timeline, and the jump-to-latest button reads
  "3 new" (the room's unread count) with a matching accessible label.
  Both live in `MessageScroller` (`with_day_pill`, `with_jump_count`).
- **Loading placeholders:** a room still loading its first page shows
  message-shaped placeholders in the current chat style instead of an
  empty pane, pulsing slowly (`motion::pulse`, still under Reduce Motion;
  GPUI Kit's Skeleton always animates, so it is not used).
- **Calmer sidebar tiles:** in two-line rows, rooms without a picture get a
  rounded-square tile tinted with the room's identity colour and a # or
  lock glyph in that colour, instead of a grey circle.
- **The update card stays closed across launches:** the closed version is
  kept in preferences (`notices.hidden_update`); a newer release shows it
  again.
- Preview flags: `--preview-loading`, `--preview-scrolled`.

## Not changed

- Header call buttons looked faint in captures only because they are
  disabled in the offline preview (and in unencrypted rooms, where the
  tooltip says calls need encryption). A live encrypted room shows them at
  normal contrast, so they were left as they are.
- The selection fill (accent at 12%, 18% dark) is shared with message focus
  and search-result tints and already reads softly; it was left as it is.

## Verification

- `cargo fmt --check`, workspace clippy and clippy with `--features capture`
  at `-D warnings`, workspace tests, and `cargo test -p twayblade --features
  capture` with an 8 MiB stack: 264 pass.
- New tests: `title_search_leaves_the_sidebar_alone`,
  `a_loading_room_shows_placeholder_messages`,
  `scrolled_up_timeline_shows_the_day_and_new_count`; the preferences
  round-trip test covers `notices.hidden_update`.
- Offline showcase on a physical Mac: sidebar tiles light and dark, loading
  in Bubbles and Minimal, Minimal hover fill, scrolled-up day pill and
  "3 new", Cmd-K with an unchanged sidebar.

## Not verified

- Live homeserver: real first-page loading time, the unread count while
  scrolled up as receipts arrive.
- Linux and Windows rendering; VoiceOver on the day pill and jump button.
