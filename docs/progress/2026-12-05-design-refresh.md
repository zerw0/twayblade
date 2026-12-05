# Design refresh: bubbles, toolbar, composer, command menu, toasts, update card

## What changed

### Message bubbles (`ui/timeline.rs`)
- Bubbles are 18 pt round with 12 × 7 pt padding. In a run from one sender,
  the corners where two bubbles meet on the sender's side tighten to 5 pt
  (`Run`). Line height inside messages is 1.42 instead of 1.625, in every
  chat style.
- The sender name uses the sender's avatar colour (contrast-checked, as in
  IRC); the 28 pt avatar heads the run beside the name.
- Reaction chips tuck under the bubble's lower edge, ringed in the
  background colour; your own reaction keeps its selected fill.
- The reply quote is a tinted inset of the bubble's colour instead of a 2 pt
  coloured left bar.
- A file is a card: type tile, name, size (`model::attachment_size`), and
  Save/Open beside them.
- A picture without caption or reply has no bubble and rounds its own
  corners (12 pt); Save and Open sit over its top-right corner on hover or
  keyboard focus.

### Floating message toolbar
- React, Reply, Edit and Reply in Thread float in a bordered, shadowed bar
  beside the bubble (Bubbles) or at the row's right end (Minimal, IRC)
  instead of holding blank width beside every message. Its buttons are
  26 pt, as in the composer (the kit's `small()` gave 19.5 pt). Beside a
  bubble it shares the bubble's top edge 8 pt away; on a text row it is
  centred on the first line.
- The bar has its own hover zone (`hovered_toolbar`), contiguous with the
  message, so moving the pointer onto it no longer closes it. Focus handles
  keep their existing keys (`reaction-action-…` etc.).

### Read receipts (`ui/conversation.rs`)
- "Seen by Mira, Kai and Alex" above the composer is now up to five stacked
  reader avatars at the right edge, plus "+N". The names stay in the
  accessible label and in the popover the faces open (anchored right).

### Composer
- One line is 40 pt tall (`COMPOSER_ROW`: the 32 pt field and 3 pt above
  and below; it was 50). The More (+) menu leads the field, Attach and
  Emoji trail it, and every button sits on the text line's centre (they
  were 4 pt low). 12 pt radius with a light shadow.
- GPUI Kit sizes a one-line textarea for a shorter line than its editor
  draws, so text lands below the field's centre. The field is raised by
  `composer_text_raise` (0.15 × font size); on a capture the icons' centre
  then falls between the text's cap-height and x-height centres (within
  1 px), for the placeholder and a draft alike.
- Send is a round 28 pt button: ghost while there is nothing to send, accent
  once there is. The thread composer matches.

### Command menu (⌘K, `ui/spotlight.rs`)
- The search panel also runs commands: New Room, New Direct Message, Join
  Space, Show or Hide Room Details, Settings, Keyboard Shortcuts, each with
  its shortcut as key caps. With an empty field they are listed under
  Commands; typing filters them by every word. Commands dispatch the same
  actions as the menu bar and shortcuts. Placeholder: "Search or run a
  command".

### Toasts
- `ui::toast` pushes a self-hiding confirmation into GPUI Kit's existing
  toast stack (top right): Text copied, Link copied (message and room),
  Room ID copied, Matrix ID copied, Attachment saved, Subspace created,
  Invitation sent, You left the room. The last four used to set the
  composer status line.

### Rolling unread counts
- Sidebar unread and mention badges roll the new number up into the pill
  when the count changes (`motion::roll_in`, 200 ms ease-out). First sight
  (launch, a new room) and Reduce Motion do not animate.

### Update card (`ui/update_card.rs`)
- While a newer release is available, a card in the window's lower-left
  corner names the version and offers the next step in place: Download,
  then progress, then Open Installer (disabled during a call), or Try Again
  after a failure. Where the app cannot download (package managers) it
  points to Settings. What's New opens Settings › General. Closing hides
  the card for that version for this session; the title-bar Update notice
  remains.

### Preview flags
- `--preview-hover`, `--preview-draft`, `--preview-spotlight-query <text>`
  and `--preview-toast` for captures.

## Verification

- `cargo fmt --check`, workspace clippy with `-D warnings`, clippy with
  `--features capture`, and `cargo test -p twayblade --features capture`
  (with CI's 8 MiB stack): 260 pass.
- New tests: `composer_and_message_toolbar_hold_their_alignment` (measured
  bounds, 0.5 pt tolerance), `bubbles_join_only_inside_a_run`,
  `badge_counts_roll_only_when_a_shown_count_changes`,
  `update_card_shows_until_closed_for_that_version`. The send-button size
  assertion in `composer_icons_have_balanced_targets_and_centres` was
  updated to the round 28 pt button.
- Checked in the offline showcase on a physical Mac (dev bundle, light and
  dark): Bubbles, Minimal, thread panel, hover toolbar in both styles,
  composer with a draft, ⌘K empty and filtered, a toast, and the update card.

## Not verified

- Live homeserver data; the update card against a real release check and
  download; the badge roll with real incoming messages (a still capture
  cannot show it).
- In the preview, Send and Open Installer show disabled because the
  preview disables sending and installing.
- Update-card dismissal is not persisted across launches.
- Linux and Windows rendering; VoiceOver on the moved controls.
- README screenshots in `docs/screenshots` were not retaken.
