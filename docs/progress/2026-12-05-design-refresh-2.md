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

## Third pass

- **Muted rooms stay readable:** the 55% fade is gone; the name uses the
  muted text colour and a bell-off icon sits where a badge would.
- **Space rail:** the selection and unread marker is a pill inset 4 pt
  inside the rail (it sat on the window edge and looked clipped).
  Unselected spaces show a tint of their identity colour with initials in
  that colour; the selected space keeps the full colour.
- **Reaction chips:** the emoji is 15 pt with the count beside it at
  11.5 pt (at label size 👀 read as "99"); chips are 24 pt tall.
- **Reader faces** above the composer are 18 pt (were 14), on a 22 pt row.
- **Thread composer** uses the main composer's one-line row: the field,
  then Attach and Send on the text line's centre (was a field above a
  toolbar row).
- **Room intro** replaces "No messages yet.": the room's tile or picture,
  "Welcome to #Room" (or the person's name in a DM), the topic, an
  encryption note when encrypted, and Invite People / Room Info.
- **Membership runs** of three or more fold into one line, such as "Robin,
  Sam and 2 others joined · Alex left · You were invited", which opens to
  every change and folds again with Show less (`membership_summary`).
- **Placeholder** reads "Message #General" (was "Write to # General").
- **Review of Settings, Notifications and the call screen:** Settings and the
  Notifications panel were consistent and left as they are (Settings' solid
  selection matches macOS System Settings). Call tiles showed their "…" and
  focus buttons on every tile at all times; they now appear when the tile is
  hovered or a button has keyboard focus, and stay while the tile is focused
  or its menu is open.
- Preview flag: `--preview-empty`.

Verification: `cargo fmt --check`, clippy (workspace and `--features capture`)
at `-D warnings`, workspace tests, and the app UI tests with an 8 MiB stack
(266 pass). New tests: `folded_membership_runs_summarise_by_kind`,
`membership_runs_fold_and_unfold`; the two call-tile tests now hover the tile
first and check its controls are hidden before. Captured in the offline
showcase on a Mac: sidebar, rail, chips, faces, thread composer, room intro,
call screen, Settings and Notifications.

Not verified: that call-tile controls appear on keyboard focus (they use
GPUI's `focus_visible`; compile-checked only), VoiceOver, Linux and Windows.
