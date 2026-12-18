# Swipe menu, moved-repository updates and package identifiers

## Built

- **No menu from a reply swipe.** With Tap to Click, a two-finger swipe can
  also register as a two-finger tap, a secondary click, which opened the
  message menu over the message being replied to. A secondary click on a
  swipeable message is now ignored during a gesture over a message and for
  400 ms after it; a deliberate right-click at any other time opens the menu.
- **Update checks follow a moved repository.** The checker refused every
  redirect, so installed apps would stop seeing releases once the repository
  moved to the `twayblade` organisation (GitHub answers the old API path with
  a 301). It now follows redirects that stay on the API's own host, at most
  three; any other redirect is still refused.
- **Package identifiers.** The winget package is `Twayblade.Twayblade`
  (publisher Twayblade); it had not been submitted to winget-pkgs, so no
  installation used the old `zerw0.Twayblade`. The AppStream developer is
  `io.github.twayblade` / Twayblade.

## Verified

- fmt, clippy and `cargo test --workspace --all-features` on macOS.
- The swipe test right-clicks the message straight after a swipe and fails
  without the guard. The update tests cover a same-host 301 being followed
  and a redirect to another host still being refused.
- The swipe guard ran in a macOS debug build; the user had not yet confirmed
  the menu no longer appears on a physical trackpad when this was written.

## Not verified

- A real GitHub 301 after the transfer (the repository has not moved yet).
- Linux and Windows.
