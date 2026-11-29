# Who reacted

The SDK-to-app projection previously discarded reaction sender identities,
keeping only the emoji, count and own-reaction flag. `Reaction::senders` now
preserves all distinct Matrix user IDs in sorted order. Sender changes also
invalidate the message group fingerprint when the count stays unchanged.
Preview fixtures now include sender IDs.

Frontend (`crates/app/src/ui/timeline.rs`):

- Hovering a reaction chip names who reacted ("Alex, Sam and you reacted
  with 👍"). Names come from the room member list, falling back to the user
  ID's local part before members load. More than eight other names collapse
  into an "N others" tail. The chip's accessibility label carries the same
  sentence. Clicking still toggles your reaction.
- The message context menu has a **Reactions** submenu after "Add
  Reaction…" when the message has reactions. It lists one row per person and
  emoji, grouped in chip order, you first and others alphabetically. Your own
  rows show "Remove" and remove that reaction; other rows are informational.
  The list scrolls past 360 pt and truncates long names.

Regression coverage checks sorted identities, removal of one/all reactions,
count consistency, group invalidation when the reacting person changes, and
the tooltip wording. Validation in the pinned Nix shell:

- `cargo fmt --all -- --check` passed.
- `cargo clippy --workspace --all-targets -- -D warnings` passed.
- `cargo test --workspace` passed. Opt-in integration and physical tests
  remain ignored.

Not yet checked: the chip tooltips and the Reactions submenu have not been
seen in a running app, against a live homeserver or Element, or on a
physical Mac, Linux or Windows machine.
