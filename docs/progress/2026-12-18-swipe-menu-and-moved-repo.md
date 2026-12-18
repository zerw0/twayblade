# Swipe menu and moved-repository update checks

## Built

- **No menu from a reply swipe.** With Tap to Click, a two-finger swipe can
  also register as a two-finger tap, a secondary click, which opened the
  message menu over the message being replied to. A secondary click on a
  swipeable message is now ignored during a gesture over a message and for
  400 ms after it; a deliberate right-click at any other time opens the menu.
- **Update checks follow a moved repository.** The checker refused every
  redirect, so installed apps would stop seeing releases if the repository
  were ever renamed or transferred (GitHub answers the old API path with a
  301). It now follows redirects that stay on the API's own host, at most
  three; any other redirect is still refused.

## Verified

- fmt, clippy and `cargo test --workspace --all-features` on macOS.
- The swipe test right-clicks the message straight after a swipe and fails
  without the guard. The update tests cover a same-host 301 being followed
  and a redirect to another host still being refused.
- The swipe guard ran in a macOS debug build; the user had not yet confirmed
  on a physical trackpad that the menu no longer appears.

## Not verified

- A real GitHub 301 (the repository stays where it is).
- Linux and Windows.
