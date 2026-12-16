# Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by
[SignPath Foundation](https://signpath.org/).

## What is signed

Skykeep's Windows programs and installers from GitHub Releases: `skykeep.exe`, the File
Explorer extension `quince_thumbs.dll`, the `.msi` and the `-setup.exe` installer. The Microsoft Store package is signed by
Microsoft. The Android APK is signed with Skykeep's own key, whose fingerprint is below.

Only files built from this repository's own source are signed. Third-party files inside an
installer keep their makers' own signatures, where they have them.

## Official downloads

Skykeep comes only from this repository's [Releases](https://github.com/YashwanthKamireddi/Skykeep/releases),
the [Microsoft Store](https://apps.microsoft.com/detail/9P6B042JNK54), the
[Snap Store](https://snapcraft.io/skykeep) and the Fedora COPR repository `yashonfed/skykeep`. Every release file has a SHA-256 checksum on its
release page. The AUR packages are community-maintained builds of these releases.

The Android APK is signed with this certificate (SHA-256):

```
61:0A:64:50:6D:95:DA:6C:CE:75:FF:0E:40:B8:59:02:FA:41:E4:0D:00:1B:BA:87:BF:40:70:FE:CB:F2:3A:FB
```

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
