# Reaction previews (#154)

The last open part of #154: a reaction newer than a room's latest message now
shows as that room's preview, e.g. "You reacted 👍 to “On my way”".

Core (`crates/core/src/activity.rs`): the SDK's latest event never counts
reactions, so `Account::reaction_previews()` streams them from sync through
an `m.reaction` event handler. The handler is registered when the stream is
created, not on its first poll, so no sync in between is missed. The queue
holds at most 64 reactions. Reactions in encrypted rooms arrive decrypted; ones
this device cannot decrypt are not seen. Each preview carries the emoji
(bounded) and a one-line excerpt of the message it reacted to. The excerpt is
loaded through the event cache or the server within 5 s, and covers text,
notice and emote messages plus file names. It is omitted for other kinds or
unreadable targets. New variant: `PreviewBody::Reaction { key, target }`.

Backend (`crates/app/src/backend.rs`): keeps the latest reaction per room for
the session. A reaction replaces a room's shown preview only when it is at
least as new, both live and when previews are requested again. A later
message takes over as usual.

Frontend (`crates/app/src/ui/activity.rs`): "You reacted 👍 to “…”", "Sam
reacted …" in rooms, "Reacted …" in direct chats, and "… to a message"
without an excerpt. The same line shows in the sidebar and the notifications
popover. `--preview-activity` includes a sample.

Known limits: reactions are remembered only while the app runs, so after a
restart the room shows its latest message again. Removing a reaction does not
withdraw its preview until the next message.

Validation in the pinned Nix shell:

- `cargo fmt --all -- --check` passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  passed.
- `cargo test --workspace --all-features` passed, with new cases for the
  wording and the newer-only overlay.
- Local Synapse `run.sh activity` passed 3 of 3 runs. The room in that test is
  now encrypted. Bob reacts to Alice's message, and both clients get the
  reaction with the decrypted message excerpt; the own flag is right on each
  side.
- Offline capture with `--preview-activity` reviewed (sidebar and popover).

Not yet checked: a live account, Element as the reacting client, and the
physical Mac, Linux and Windows machines.
