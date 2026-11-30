# Keyboard Tab order (#51)

Part of the #51 accessibility pass: the keyboard-only check that was still
open. It ran in the offline test harness, which presses Tab inside a test
window. The macOS Accessibility API could not be used for this: a script
driving the real app needs the app frontmost for the whole walk.

Walking the preview window found two problems, both fixed in
`crates/app/src/ui/timeline.rs`:

- **⇧Tab got stuck on a message's action buttons.** Add Reaction, Reply, Edit
  and Reply in Thread each registered their focus handle twice: on the button
  and on the wrapper that faded it in. GPUI adds one Tab-order entry per
  registration, so ⇧Tab from the button landed on the wrapper's entry for the
  same handle and focus never moved. The wrapper no longer tracks focus. The
  bar still shows while one of its buttons has keyboard focus, because focus
  inside the cursor message already shows it (`message_cursor_focused`).
- **Every sender name was a Tab stop.** Each timeline is meant to be one Tab
  stop (its cursor message, see `ui::focus`). However, the sender name above
  each run of messages was always reachable, so in a long history Tab stepped
  through every visible name. A run's name is now a Tab stop only while the
  run holds the cursor. In IRC style it follows the message's own controls.

Tab order in the preview after the fix (23 stops, wraps round):

- search;
- notifications, settings, account;
- Home, the space, Add a space, Space Home, Create a room;
- each room row (with the section's Create Room… after the first);
- Favourite, members, pinned, Room Info;
- the cursor message, its Add Reaction;
- the message field, emoji.

Every stop had an accessible label except the message row, which is a
container. Its label is read by screen readers but not exposed to the
harness's registry.

Verification:

- `tab_and_shift_tab_cycle_the_window_without_traps` walks the full Tab cycle,
  presses ⇧Tab from every stop and asserts that it moves, and makes a full ⇧Tab
  round from the message field.
- It fails on the old code for each bug separately: "⇧Tab stayed on stop 19"
  and "another run's sender name is a Tab stop".
- fmt, clippy and the workspace tests pass.

Not covered:

- VoiceOver reading order and announcements on a physical Mac.
- Tab order inside sheets, settings and the thread panel, beyond the existing
  focus-trap tests.
- Orca and Narrator.
