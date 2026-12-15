<p align="center">
  <img src="docs/media/icons/logo.png" alt="Skykeep logo" width="96" height="96">
</p>

<h1 align="center">Skykeep</h1>

<p align="center"><strong>Your iPhone's iCloud, on Windows, Linux and Android.</strong><br>Apple Notes, Reminders, Calendar, Contacts, iCloud Drive and iCloud Photos as native apps, kept on your device and synced both ways with your iPhone, iPad and Mac.</p>

<p align="center">
  <a href="ARCHITECTURE.md"><img src="https://img.shields.io/badge/built_with-Rust-2f9bff?style=flat-square&labelColor=1c1c1e&color=2f9bff&logo=rust&logoColor=white" alt="Built with Rust"></a>
  <a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest"><img src="https://img.shields.io/github/v/release/YashwanthKamireddi/Skykeep?style=flat-square&labelColor=1c1c1e&color=2f9bff&label=release" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2f9bff?style=flat-square&labelColor=1c1c1e&color=2f9bff" alt="GPL-3.0 license"></a>
</p>

<p align="center"><a href="https://apps.microsoft.com/detail/9P6B042JNK54"><img src="https://get.microsoft.com/images/en-us%20dark.svg" alt="Get it from Microsoft" height="48"></a>&nbsp;&nbsp;<a href="https://snapcraft.io/skykeep"><img src="https://snapcraft.io/static/images/badges/en/snap-store-black.svg" alt="Get it from the Snap Store" height="48"></a></p>

<p align="center"><a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest">Download</a> · <a href="#install">Install</a> · <a href="docs/faq.md">FAQ</a> · <a href="ARCHITECTURE.md">Architecture</a></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/hero-anim-dark.webp">
    <source media="(prefers-color-scheme: light)" srcset="docs/media/hero-anim-light.webp">
    <img src="docs/media/hero-anim-light.webp" width="838" alt="Skykeep's Home with its six apps; Notes, Reminders, Calendar, Contacts, Drive and Photos each open from their card in a window of their own">
  </picture>
</p>

## Features

- **Six apps, one library.** Notes, Reminders, Calendar, Contacts, Drive and Photos, each with its own window and launcher icon, reading a local library so they open instantly and work offline.
- **Real folders.** iCloud Drive and Photos appear in File Explorer and Linux file managers, and saves from Word, Excel, Obsidian or KeePass go into the same iCloud file.
- **Always in sync.** Changes arrive over Apple's own push channel, your edits show at once, and they're sent in order when you're back online.
- **Alerts without a window open.** Reminder and event alerts ring from the tray, as your phone's would.
- **Back up iCloud.** Every original photo and video, and all of iCloud Drive, copied to a folder or drive you choose and kept current.
- **Send to iPhone.** Right-click any file and send it to your phone.
- **Connections.** AI apps that speak MCP, such as Claude, can read and change your Notes, Reminders and Calendar, with your approval for anything shared.
- **Scriptable.** A [`skykeep` command](docs/cli.md) and, on Linux, [D-Bus](docs/dbus.md) for launchers, status bars and scripts.

## On Android

Notes, Reminders, Photos and iCloud Drive as apps, with your iCloud contacts and calendars inside Android's own Contacts and Calendar.

<p align="center">
  <a href="docs/media/android/home-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/home-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/home-light.webp"><img src="docs/media/android/home-light.webp" width="260" alt="Home: the account and each service syncing"></picture></a>
  <a href="docs/media/android/notes-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/notes-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/notes-light.webp"><img src="docs/media/android/notes-light.webp" width="260" alt="Notes, pinned first"></picture></a>
  <a href="docs/media/android/photos-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/photos-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/photos-light.webp"><img src="docs/media/android/photos-light.webp" width="260" alt="The photo library by month"></picture></a>
</p>

## Privacy and security

Skykeep runs only on your devices and talks only to Apple, plus any calendar or contact servers you add and GitHub for its own updates. There are no Skykeep servers, accounts or analytics. You sign in exactly as on icloud.com, your session stays in your system keyring, and every release is built in the open by GitHub Actions. More in the [FAQ](docs/faq.md#is-skykeep-safe-to-use-with-my-apple-account), [PRIVACY.md](PRIVACY.md) and [SECURITY.md](.github/SECURITY.md).

## Install

| Platform | Installation |
|---|---|
| **Windows** | [Microsoft Store](https://apps.microsoft.com/detail/9P6B042JNK54), signed by Microsoft and kept up to date by the Store. Or the [installer](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-x64-setup.exe). |
| **Linux stores** | [Snap Store](https://snapcraft.io/skykeep)<br>Fedora and Fedora Asahi: `sudo dnf copr enable yashonfed/skykeep && sudo dnf install skykeep`<br>Arch: `yay -S skykeep` |
| **Linux files** | [`.deb`](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-amd64.deb) ([ARM](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-arm64.deb)), [`.rpm`](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-x86_64.rpm) ([ARM](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-aarch64.rpm)), or the [AppImage](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-x86_64.AppImage) for any other Linux |
| **Android** | [Obtainium](https://apps.obtainium.imranr.dev/redirect?r=obtainium://add/https://github.com/YashwanthKamireddi/Skykeep), which keeps it up to date, or the [APK](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-android.apk) from GitHub Releases. Android 10 or newer |

Every file and its checksum is on the [latest release](https://github.com/YashwanthKamireddi/Skykeep/releases/latest). The stores, the Windows installer and the AppImage update themselves; for a `.deb` or `.rpm`, install the new one over the old.

<details>
<summary>Commands for each Linux file, and fixes for Fedora, openSUSE and the AppImage</summary>

```sh
sudo apt install ./Skykeep-linux-amd64.deb                          # Ubuntu, Debian, Mint
sudo dnf install ./Skykeep-linux-x86_64.rpm                         # Fedora
sudo zypper install --allow-unsigned-rpm ./Skykeep-linux-x86_64.rpm # openSUSE Tumbleweed
chmod +x Skykeep-linux-x86_64.AppImage && ./Skykeep-linux-x86_64.AppImage
sudo snap install skykeep && sudo snap connect skykeep:password-manager-service
```

The Snap's second command lets it keep you signed in through your keyring. On Ubuntu the AppImage needs `libfuse2t64` once (`libfuse2` on 22.04). Fedora and openSUSE leave out the decoder for iPhone photos (HEIC) for patent reasons: on Fedora, enable RPM Fusion and `sudo dnf install libheif-freeworld`; on openSUSE, add Packman and install `libheif1`. For Drive and Photos as folders on Arch, also `sudo pacman -S fuse3`.
</details>

Using Advanced Data Protection? Turn on **Access iCloud Data on the Web** first (iPhone: Settings, your name, iCloud).

## Official downloads

Skykeep comes only from the links above. The AUR packages are community-maintained builds of these releases. Windows builds: free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/), as the [Code signing policy](CODE_SIGNING_POLICY.md) describes. The Android APK is signed with this certificate (SHA-256):

```
61:0A:64:50:6D:95:DA:6C:CE:75:FF:0E:40:B8:59:02:FA:41:E4:0D:00:1B:BA:87:BF:40:70:FE:CB:F2:3A:FB
```

## Contributing

Bug reports, packaging for your distro, design ideas and code are all welcome. [CONTRIBUTING.md](.github/CONTRIBUTING.md) has the setup and a map of the code, and [Discussions](https://github.com/YashwanthKamireddi/Skykeep/discussions) is the place for questions and ideas. Security problems go to a [private report](https://github.com/YashwanthKamireddi/Skykeep/security/advisories/new).

## License

Skykeep is free and open source under the [GPL-3.0](LICENSE).

Copyright (C) 2026 Yashwanth Kamireddi. Skykeep is an independent app, not made or endorsed by Apple Inc. Apple, iCloud, iPhone, iPad and Mac are trademarks of Apple Inc., registered in the U.S. and other countries and regions.
