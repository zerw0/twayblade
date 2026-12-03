# A refused Keychain prompt no longer locks you out (#245)

Release builds are ad-hoc signed, so after each update macOS asks whether
Twayblade may use its saved session in the Keychain. Choosing Deny (or a
locked keychain) used to leave the app stuck:

- The launch restore failed with a generic storage error, and the app then
  dropped its backend. Without a backend, the sign-in screen's buttons did
  nothing; only quitting and reopening helped.
- Signing in again as the same user was refused as a duplicate, with advice
  to use the account menu, which wasn't available.

## Change

- `platform`: `SecretStoreError` is now `Unavailable` or `Denied`. `Denied`
  is set from the macOS status inside the `keyring` error:
  errSecAuthFailed (Deny), errSecUserCanceled and errSecInteractionNotAllowed
  (locked keychain).
- `core`: a refused read during launch restore (or the legacy-slot
  migration) returns `AuthError::CredentialDenied`. Nothing is changed or
  removed.
- App: a failed launch restore keeps the backend. The sign-in screen shows
  the reason and a primary **Try Again** button next to **Sign in**. Try
  Again runs the restore again, which shows the Keychain prompt again. The
  macOS message says to choose Always Allow. The duplicate-account message
  now also mentions Try Again.

The prompt itself still appears after each update. Removing it needs a
Developer ID signature, which isn't planned.

## Verification

- Compile, lint and test with `--all-features`, as in CI.
- Offline: `a_refused_keychain_access_is_told_apart` (status codes map to
  `Denied` or `Unavailable`) and the GPUI test
  `a_refused_restore_offers_try_again_next_to_sign_in` (Try Again appears
  only after a failed restore, Sign in stays usable, an opened account
  clears it).
- Not run: choosing Deny on a real prompt in an updated, ad-hoc signed
  bundle. Checking that needs installing the next release over this one.
  Linux and Windows: no Denied mapping, so Try Again appears with the
  general storage message.
