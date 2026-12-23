# Security policy

## Reporting a vulnerability

Please report vulnerabilities privately, not in a public issue:
[open a private report](https://github.com/zerw0/twayblade/security/advisories/new)
(GitHub's **Report a vulnerability** button on the Security tab).

Include the version, your operating system, what an attacker can do, and the
steps to reproduce it. Use test accounts. Leave out access tokens, recovery
keys and other people's messages.

## Supported versions

Twayblade is pre-release software. Only the newest release gets fixes.

## What builds do and don't prove

- Builds are not notarised, and Windows builds are not signed. The macOS app is
  signed with a self-signed certificate, which keeps Keychain approval across
  updates but doesn't prove who built it.
- Releases built by the current workflow carry a GitHub build attestation. It
  shows that a file came from this repository's workflow:

  ```sh
  gh attestation verify <file> --repo zerw0/twayblade
  ```

- `SHA256SUMS` comes from the same release as the files it lists. It catches a
  damaged download, not a compromised release. The in-app download relies on it
  and doesn't check the attestation.
