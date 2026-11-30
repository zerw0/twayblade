# File names in message previews (#154)

The room-list and notifications previews showed "File" for every attachment.
Issue #154 asked for the file name.

Core (`crates/core/src/activity.rs`): `PreviewBody::File` now carries the
attachment's file name (`filename`, falling back to `body` as the spec
allows). It is cut to the first non-empty line and 160 characters, the same
bound text previews use, so a crafted name cannot break a row.

Frontend (`crates/app/src/ui/activity.rs`): the preview line shows the name
with the usual prefix ("Sam: notes.pdf", "You: notes.pdf", or the name alone
in a direct chat). It falls back to "File" when the name is empty. Images,
video and audio keep their kind words.

Validation in the pinned Nix shell:

- `cargo fmt --all -- --check` passed.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  passed.
- `cargo test --workspace --all-features` passed, with new cases for the
  file-name line and the empty-name fallback.

Still open on #154: "You reacted ❤ to …" previews. The SDK's latest event
does not report reactions, so this needs separate work. Not yet seen live
against a homeserver.
