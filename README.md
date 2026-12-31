<p align="center">
  <img src="docs/media/icons/logo.png" alt="Skykeep logo" width="96" height="96">
</p>

<h1 align="center">Skykeep</h1>

<p align="center"><strong>Your iPhone's iCloud, on Windows, Linux and Android.</strong><br>Apple Notes, Reminders, Calendar, Contacts, iCloud Drive and iCloud Photos as native apps, kept on your device and synced both ways with your iPhone, iPad and Mac.</p>

<p align="center"><strong>English</strong> · <a href="README.es.md">Español</a> · <a href="README.de.md">Deutsch</a> · <a href="README.id.md">Bahasa Indonesia</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a></p>

<p align="center">
  <a href="ARCHITECTURE.md"><img src="https://img.shields.io/badge/built_with-Rust-2f9bff?style=flat-square&labelColor=1c1c1e&color=2f9bff&logo=rust&logoColor=white" alt="Built with Rust"></a>
  <a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest"><img src="https://img.shields.io/github/v/release/YashwanthKamireddi/Skykeep?style=flat-square&labelColor=1c1c1e&color=2f9bff&label=release" alt="Latest release"></a>
  <a href="https://github.com/YashwanthKamireddi/Skykeep/releases"><img src="https://img.shields.io/github/downloads/YashwanthKamireddi/Skykeep/total?style=flat-square&labelColor=1c1c1e&color=2f9bff&label=downloads" alt="Downloads"></a>
  <a href="#install"><img src="https://img.shields.io/badge/platforms-Windows%20%C2%B7%20Linux%20%C2%B7%20Android-2f9bff?style=flat-square&labelColor=1c1c1e" alt="Windows, Linux and Android"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2f9bff?style=flat-square&labelColor=1c1c1e" alt="GPL-3.0 license"></a>
</p>

<p align="center"><a href="https://apps.microsoft.com/detail/9P6B042JNK54"><img src="docs/media/badges/windows.svg" alt="Download for Windows (Microsoft Store)" height="52"></a>&nbsp;<a href="#linux"><img src="docs/media/badges/linux.svg" alt="Download for Linux" height="52"></a>&nbsp;<a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-android.apk"><img src="docs/media/badges/android.svg" alt="Download for Android" height="52"></a></p>

<p align="center"><a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest">Download</a> · <a href="#install">Install</a> · <a href="docs/faq.md">FAQ</a> · <a href="#how-its-built">How it's built</a> · <a href="#build-from-source">Build from source</a></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/hero-anim-dark.webp">
    <source media="(prefers-color-scheme: light)" srcset="docs/media/hero-anim-light.webp">
    <img src="docs/media/hero-anim-light.webp" width="838" alt="Skykeep's Home with its six apps; Notes, Reminders, Calendar, Contacts, Drive and Photos each open from their card in a window of their own">
  </picture>
</p>

## Six apps, one library

Each app has its own window and launcher icon and reads a library on your computer, so it opens instantly and works offline.

<table>
<tr>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/notes.png" width="24" height="24" alt="">&nbsp;Notes</h3>
Folders, tags, checklists, tables, pictures and locked notes.

<a href="docs/media/notes-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/notes-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/notes-light.webp"><img src="docs/media/notes-light.webp" width="410" alt="Notes: folders, pinned notes, and a note with a tag, a link, a picture, a checklist and a table"></picture></a>
</td>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/reminders.png" width="24" height="24" alt="">&nbsp;Reminders</h3>
Lists, sections, subtasks, flags, tags and smart lists.

<a href="docs/media/reminders-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/reminders-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/reminders-light.webp"><img src="docs/media/reminders-light.webp" width="410" alt="Reminders: a list with sections, subtasks, flags and tags, with smart lists beside it"></picture></a>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/calendar.png" width="24" height="24" alt="">&nbsp;Calendar</h3>
Day to year, with reminders and CalDAV accounts.

<a href="docs/media/calendar-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/calendar-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/calendar-light.webp"><img src="docs/media/calendar-light.webp" width="410" alt="Calendar: a week with four calendars, an all-day trip, a birthday and reminders"></picture></a>
</td>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/contacts.png" width="24" height="24" alt="">&nbsp;Contacts</h3>
Every field, lists, photos and related names.

<a href="docs/media/contacts-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/contacts-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/contacts-light.webp"><img src="docs/media/contacts-light.webp" width="410" alt="Contacts: a full card with photos, lists and related names"></picture></a>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/drive.png" width="24" height="24" alt="">&nbsp;iCloud Drive</h3>
Thumbnails, and a real folder on your computer.

<a href="docs/media/drive-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/drive-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/drive-light.webp"><img src="docs/media/drive-light.webp" width="410" alt="iCloud Drive: a folder in grid view with picture and document thumbnails"></picture></a>
</td>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/photos.png" width="24" height="24" alt="">&nbsp;Photos</h3>
The whole library, every photo at full size.

<a href="docs/media/photos-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/photos-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/photos-light.webp"><img src="docs/media/photos-light.webp" width="410" alt="Photos: the library by month, with videos, favourites and albums"></picture></a>
</td>
</tr>
</table>

## Around them

- **Real folders.** iCloud Drive and Photos appear in File Explorer and Linux file managers, and saves from Word, Excel, Obsidian or KeePass go into the same iCloud file. Files come down as you open them, or keep all of Drive on your computer with one switch.
- **Always in sync.** Changes arrive over Apple's own push channel, your edits show at once, and they're sent in order when you're back online.
- **Your iCloud, backed up.** Every original photo and video, and all of iCloud Drive, copied to a folder or drive you choose and kept current. Then free up iCloud space: only what is safely in the backup goes.
- **One search.** Find anything across every app at once.
- **Alerts without a window open.** Reminder and event alerts ring from the tray, as your phone's would (on GNOME, with a tray extension).
- **Send to iPhone.** Right-click a file: a photo lands in Photos on your phone, anything else in Files.
- **Scriptable.** A [`skykeep` command](docs/cli.md) for launchers, status bars and scripts, and your iCloud Reminders in Thunderbird and other CalDAV apps on the same computer.

## Works with your AI app, if you want it to

Ask Claude, Codex, Cursor, Gemini CLI, VS Code or LM Studio "what's on this week?", "add firewood to Cabin Weekend", "move the dentist to Friday" or "find my note about the lake", and it works with your own Notes, Reminders, Calendar and Contacts. It can also find files in your Drive, read the text ones, and find photos by date, name or album. There it only looks: it changes nothing, and never sees the pictures.

<p align="center"><a href="docs/media/connections-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/connections-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/connections-light.webp"><img src="docs/media/connections-light.webp" width="640" alt="Skykeep asking before a change: Claude wants to add 3 reminders to Cabin Weekend, with Deny and Allow"></picture></a></p>

- **Off until you add an app.** Skykeep has no AI of its own.
- **You decide.** Choose what each app can see, and Skykeep asks you before each change unless you tell it not to.
- **Nothing hidden.** Activity lists what each app read and changed, with Undo for nearly every change.
- **Private if you like.** With LM Studio the model can run on your own computer. Any other app may send what it reads to the company behind it, and locked notes and hidden photos are never shared.

Set it up in Settings › Connections, on Windows and Linux. It speaks MCP, so other apps that do can connect too.

## On Android

All six in one app, with search across everything, home screen widgets, and alerts that ring on your phone. Your contacts and calendars are in Android's own apps too.

<p align="center">
  <a href="docs/media/android/notes-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/notes-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/notes-light.webp"><img src="docs/media/android/notes-light.webp" width="260" alt="Notes, pinned first"></picture></a>
  <a href="docs/media/android/calendar-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/calendar-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/calendar-light.webp"><img src="docs/media/android/calendar-light.webp" width="260" alt="Calendar: the month, with the day's events under it"></picture></a>
  <a href="docs/media/android/photos-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/photos-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/photos-light.webp"><img src="docs/media/android/photos-light.webp" width="260" alt="The photo library by month"></picture></a>
</p>

## Privacy and security

Skykeep runs only on your devices and talks only to Apple, plus any calendar or contact servers you add and GitHub for its own updates. There are no Skykeep servers, accounts or analytics. You sign in exactly as on icloud.com, your password is never sent, not even to Apple, and stays with your session in your system keyring, or isn't kept at all if you prefer. Every release is built in the open by GitHub Actions. More in the [FAQ](docs/faq.md#is-skykeep-safe-to-use-with-my-apple-account), [PRIVACY.md](PRIVACY.md) and [SECURITY.md](.github/SECURITY.md).

## How it's built

A Rust engine with a light [Tauri](https://tauri.app) window on top. One codebase covers Windows and Linux on x86 and ARM, and the Android app runs the same engine through UniFFI.

- Every screen reads a local SQLite library, never the network, so it opens instantly, online or not.
- Changes from your iPhone arrive over Apple's own push channel. Nothing polls, and the engine idles under 0.1% of one CPU core.
- Your edits show at once and go out through an outbox: in order, held while offline, safe to send twice.
- Notes merge with Apple's own CRDT, so typing on two devices at once keeps both edits.
- Each release runs 2,000+ Rust tests and is installed and launched on Ubuntu, Debian, Mint, Fedora, openSUSE, Arch and Windows before it ships.

| Crate | What it does |
|---|---|
| [`quince-core`](crates/quince-core) | The local library: SQLite, migrations and the outbox every change goes through |
| [`quince-icloud`](crates/quince-icloud) | Apple's web services, one module per service |
| [`quince-sync`](crates/quince-sync) | Reads iCloud into the library and sends the outbox |
| [`quince-auth`](crates/quince-auth) | Sign-in (SRP), two-factor codes, security keys and the session |
| [`quince-vfs`](crates/quince-vfs) | iCloud Drive and Photos as folders: FUSE on Linux, Cloud Files on Windows |
| [`quince-connect`](crates/quince-connect) | Connections: the MCP server for AI apps, with access levels and approvals |
| [`quince-mobile`](crates/quince-mobile) | The engine for Android, through UniFFI |
| [`src-tauri`](src-tauri), [`src`](src) | The desktop app and its React interface |

[ARCHITECTURE.md](ARCHITECTURE.md) has the full tour.

## Install

### Windows

Windows 10 (version 2004 or later) and Windows 11, on x64 and ARM.

- **[Microsoft Store](https://apps.microsoft.com/detail/9P6B042JNK54)** (recommended): signed by Microsoft and updated by the Store.
- **Installer:** [x64](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-x64-setup.exe) · [ARM64](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-arm64-setup.exe) · [MSI](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-x64.msi) for managed installs. The installer keeps Skykeep up to date. It isn't signed yet, so Windows warns first: choose **More info**, then **Run anyway**. The Store version has no warning.

### Linux

From a store, which keeps Skykeep up to date:

| Store | Command |
|---|---|
| [Snap Store](https://snapcraft.io/skykeep) | `sudo snap install skykeep && sudo snap connect skykeep:password-manager-service` |
| Fedora and Fedora Asahi (COPR) | `sudo dnf copr enable yashonfed/skykeep && sudo dnf install skykeep` |
| Arch (AUR) | `yay -S skykeep` |

Or a package file from the [latest release](https://github.com/YashwanthKamireddi/Skykeep/releases/latest):

| Format | x86_64 | ARM64 | Install |
|---|---|---|---|
| `.deb` (Ubuntu 24.04, Debian 13, Mint 22 or newer) | [download](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-amd64.deb) | [download](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-arm64.deb) | `sudo apt install ./Skykeep-linux-amd64.deb` |
| `.rpm` (Fedora, openSUSE) | [download](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-x86_64.rpm) | [download](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-aarch64.rpm) | `sudo dnf install ./Skykeep-linux-x86_64.rpm` |
| AppImage (anything else, Ubuntu 22.04 or newer) | [download](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-x86_64.AppImage) | | `chmod +x Skykeep-linux-x86_64.AppImage && ./Skykeep-linux-x86_64.AppImage` |

The AppImage updates itself. A `.deb` or `.rpm` tells you when a new version is out; install the new one over the old.

To run the desktop app in a container, see [Docker on Linux](packaging/docker/README.md).

<details>
<summary>Notes for Ubuntu, Fedora, openSUSE and Arch</summary>

- **Snap:** the second command lets Skykeep keep you signed in through your keyring.
- **AppImage on Ubuntu:** needs `libfuse2t64` once (`libfuse2` on 22.04).
- **iPhone photos (HEIC) on Fedora and openSUSE:** these leave the decoder out for patent reasons. On Fedora, enable RPM Fusion and `sudo dnf install libheif-freeworld`; on openSUSE, add Packman and install `libheif1`.
- **openSUSE Tumbleweed:** `sudo zypper install --allow-unsigned-rpm ./Skykeep-linux-x86_64.rpm`
- **Arch:** for Drive and Photos as folders, also `sudo pacman -S fuse3`.
</details>

### Android

Android 10 or newer, 64-bit ARM. Install with [Obtainium](https://apps.obtainium.imranr.dev/redirect?r=obtainium://add/https://github.com/YashwanthKamireddi/Skykeep), which keeps it up to date, or download the [APK](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-android.apk).

### Sign in

Sign in with your Apple Account and approve it on your iPhone, iPad or Mac, as for icloud.com. Using Advanced Data Protection? Turn on **Access iCloud Data on the Web** first (iPhone: Settings, your name, iCloud).

## Build from source

```sh
git clone https://github.com/YashwanthKamireddi/Skykeep.git && cd Skykeep
npm ci
scripts/run.sh     # builds the interface and the app, then opens it
npm run live       # interface work, reloading as you save
```

The Rust toolchain is pinned in `rust-toolchain.toml`. [CONTRIBUTING.md](.github/CONTRIBUTING.md) lists what each system needs (Linux, Windows, Android) and how to run the tests.

## Contributing

Bug reports, packaging for your distro, design ideas and code are all welcome. [CONTRIBUTING.md](.github/CONTRIBUTING.md) has the setup and a map of the code, and [Discussions](https://github.com/YashwanthKamireddi/Skykeep/discussions) is the place for questions and ideas. Security problems go to a [private report](https://github.com/YashwanthKamireddi/Skykeep/security/advisories/new).

## License

Skykeep is free and open source under the [GPL-3.0](LICENSE). Windows builds follow the [code signing policy](CODE_SIGNING_POLICY.md).

Copyright (C) 2026 Yashwanth Kamireddi. Skykeep is an independent app, not made or endorsed by Apple Inc. Apple, iCloud, iPhone, iPad and Mac are trademarks of Apple Inc., registered in the U.S. and other countries and regions. The Android robot is reproduced from work created and shared by Google, used under the Creative Commons 3.0 Attribution License. Tux was drawn by Larry Ewing with The GIMP.
