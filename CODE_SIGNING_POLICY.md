# Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by
[SignPath Foundation](https://signpath.org/).

## What is signed

Skykeep's Windows programs and installers from GitHub Releases: `skykeep.exe`, the File
Explorer extension `quince_thumbs.dll`, the `.msi` and the `-setup.exe` installer. Chocolatey
and Scoop install that same signed installer. The Microsoft Store package is signed by
Microsoft. The Android APK is signed with Skykeep's own key, whose fingerprint the README
shows.

Only files built from this repository's own source are signed. Third-party files inside an
installer keep their makers' own signatures, where they have them.

## How a file gets signed

- Every release is built from this repository by GitHub Actions on GitHub's own machines
  ([release.yml](.github/workflows/release.yml), [windows.yml](.github/workflows/windows.yml)).
  No file built anywhere else is ever sent for signing.
- SignPath checks that each signing request comes from that workflow, for that commit, and
  that every file names Skykeep and the release's version.
- Every signing request of a release is approved by hand by an approver below before anything
  is signed.
- The signing key never leaves SignPath. Nobody on the project holds it.

## Team

- Committers and reviewers: [Yashwanth Kamireddi](https://github.com/YashwanthKamireddi)
- Approvers: [Yashwanth Kamireddi](https://github.com/YashwanthKamireddi)

Changes from anyone else come as pull requests, and a reviewer reads every one before it is
merged. Everyone on the team signs in to GitHub and SignPath with two-factor authentication.

## Privacy

Skykeep sends your data only to Apple and to the calendars and servers you add yourself. Copies
that update themselves also ask GitHub's release servers for a new version, sending nothing
about you (Settings ▸ Software Update turns that off). Skykeep has no servers or analytics of
its own. The [privacy policy](PRIVACY.md) has the details.

## Reporting

A signed file that looks wrong, or any misuse of the certificate: open a
[private security report](https://github.com/YashwanthKamireddi/Skykeep/security/advisories/new).
