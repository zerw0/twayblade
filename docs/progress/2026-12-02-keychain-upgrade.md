# Accounts lost after an update

The owner's accounts disappeared after updating the Homebrew build. The
account list (`accounts.json`) was empty and every encrypted store under
`sessions/` was deleted, while the Keychain still held all four `twayblade`
session items.

## Cause

- Debug builds keep their credentials in a separate Keychain service
  (`twayblade.development`) but shared the installed app's data folder: the
  same `accounts.json` and `sessions/`. The Keychain held two
  `twayblade.development` sessions from 29–30 November, so debug runs had
  added accounts to that shared list.
- At launch, an account whose credential lookup came back empty was treated
  as signed out: its entry was removed, and its encrypted store and Keychain
  slot were deleted. So a debug run deleted the installed app's accounts (it
  can't see the release service), and the installed app deleted the debug
  ones. The installed app's Keychain items survived because the debug build
  looked for them in the other service.

Ad-hoc signing was ruled out as the cause of the loss. Every update did add
another `cdhash` to each item's access list (the owner approved access after
each update), so the Keychain prompt on update remains. See "Not done".

## Change

- Debug builds use their own folder (`Twayblade Development`) for accounts,
  stores and the instance lock. Preferences are still shared. The pre-rename
  folder migration runs only in release builds.
- A missing or unusable credential at launch no longer deletes anything. The
  entry is marked `missing` and its store is kept. It is hidden from the
  launch choice and from the account switcher, and the next account opens.
- At the next launch, a `missing` account whose credential is readable again
  is brought back.
- When the same user signs in again, the new sign-in is not refused as a
  duplicate. It supersedes the missing entry and removes the old store and
  slot, because that device's keys can't be used without its credential.

## Related fixes from a scan for the same kind of problem

- **Settings:** debug builds also get their own settings folder (preferences
  and emoji recents), through one `twayblade_platform::project_dirs()`
  helper. Settings now load field by field: a value this build doesn't
  recognise (a newer version's colour scheme, say) resets only that field.
  It used to reset its whole section (all of appearance), and the next save
  wrote that back.
- **Emoji recents:** an unreadable `emoji.json` is kept as `emoji.json.bak`
  instead of being overwritten by the next pick. Missing fields fall back to
  their defaults.
- **Notifications:** switching accounts no longer removes every delivered
  macOS notification; it only drops a deferred launch target. Signing out,
  or discarding a revoked session, removes only that account's delivered
  notifications (matched by the identity stored in each notification) and
  its waiting responses. This used to remove the other accounts' too.

Found but not changed: if you deny the Keychain prompt, the app says "Unlock
your OS credential store". Signing in again as that user is then refused as
a duplicate, because the account is still listed. Nothing is lost. The fix
needs a sign-in UI change, so it is left for a separate issue.

## Verification

- Compile: `cargo fmt --check`, `cargo clippy --workspace --all-targets -D
  warnings`, workspace tests.
- Offline: `a_missing_account_is_hidden_until_found_or_superseded`, which
  also checks that old index files without the field still read. The
  preferences round-trip test now checks that an unreadable field keeps the
  rest of its section. The activation tests check that clearing one
  account's notifications keeps another's deferred click, and that an
  expired target still identifies its account.
- Not run: removing delivered notifications in a bundled app. The macOS
  path is compile-checked only. It needs a physical check with two signed-in
  accounts.
- Real macOS Keychain under an isolated service on a physical Mac:
  `a_missing_credential_keeps_the_account_and_its_store` (lost credential →
  store kept and entry hidden; credential back → account restored; same user
  signs in again → old entry and store removed). The existing
  `single_session_slot_migrates_and_interrupted_sign_ins_are_removed` still
  passes.

## Not done

- The owner's lost stores can't be recovered. Signing in again needs the
  recovery key or key backup to keep message history.
- Releases are still ad-hoc signed, so macOS asks for Keychain access after
  each update. A paid Developer ID isn't planned. A fixed self-signed CI
  identity would make the access list match across builds, but the Keychain
  partition list still records a `cdhash` for non-Apple certificates, so it
  may still prompt. Not verified, because the prompt doesn't appear reliably
  from a terminal-launched probe.
- A `macos/build.sh --release` bundle shares the installed app's folder and
  Keychain service. That is safe after this change, but the two still share
  accounts.
- Linux and Windows: compile only. Folder names there follow `directories`
  (`twayblade-development` style).
