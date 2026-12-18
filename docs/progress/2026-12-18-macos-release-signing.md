# Stable macOS release signing

## Built

Release builds were signed ad hoc, so every update had a new code signature
and macOS asked again whether Twayblade may use its saved session in the
Keychain. CI now imports a self-signed "Twayblade Release" code-signing
identity from the `MACOS_SIGNING_P12` and `MACOS_SIGNING_PASSWORD` repository
secrets into a temporary keychain, and `macos/build.sh` signs with it. The
app's designated requirement is its identifier plus that certificate, so it
stays the same across updates. Without the secrets (forks), builds still sign
ad hoc.

The certificate is valid until 2036. Its private key exists only in the
repository secrets and the maintainer's offline backup; replacing it changes
the designated requirement again and costs every user one more Keychain
prompt.

## Verified

- Manual build run 49776169789 on the branch: all platforms built; the
  downloaded macOS app reports `Authority=Twayblade Release`, designated
  requirement `identifier "com.twayblade.desktop" and certificate root =
  H"8a041535dbe76a5598165a1c08fea00d1064d06a"`, and passes
  `codesign --verify --deep --strict`.

## Not verified

- That an update between two releases signed this way keeps the Keychain
  approval. The first signed release still asks once, since existing items
  were approved for ad-hoc builds; the release after it should not.
- Gatekeeper is unchanged: the app is still not notarised, so the first launch
  still needs Open Anyway.
