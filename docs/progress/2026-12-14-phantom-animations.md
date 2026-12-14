# Phantom animations

## Built

One-shot animations replayed whenever their element was rebuilt (a list
reorder, a row scrolled out of the virtualized timeline and back), because
the state that started them was never cleared.

- **Sidebar hover fade-out.** The room the pointer last left stayed marked as
  fading out, so rebuilding its row replayed the fade (a highlight on a row
  nobody was touching). The mark now clears once the 150 ms fade has played.
- **Swipe-to-reply return.** The last swiped message stayed marked as sliding
  back and slid in again after scrolling out of view and back. The mark now
  clears after the 180 ms return.
- **Loading placeholders.** Opening an already cached room flashed the
  message skeleton before its timeline arrived. Placeholders now appear only
  after 300 ms of loading; until then the pane stays empty.

## Verified

- Compile, clippy and `cargo test --workspace --all-features`
  (`RUST_MIN_STACK=8388608`) on macOS.
- Offline UI tests: the left room and the swipe return are forgotten after
  their animations.
- Physical Mac, debug build with a live account: the user confirmed all three
  no longer occur.

## Not verified

- The skeleton delay has no offline test (the preview harness never starts
  the room load clock).
- Linux and Windows.
