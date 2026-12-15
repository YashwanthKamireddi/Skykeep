<p align="center">
  <img src="docs/media/icons/logo.png" alt="Skykeep logo" width="96" height="96">
</p>

<h1 align="center">Skykeep</h1>

<p align="center"><strong>Your iPhone's Notes, Reminders, Calendar, Contacts, Drive and Photos. On Windows, Linux and Android.</strong><br>Skykeep is a free, open-source app that brings Apple Notes, Reminders, Calendar, Contacts, iCloud Drive and iCloud Photos to Windows, Linux and Android, kept on your device and synced both ways with your iPhone, iPad and Mac. It's a native app with a Rust engine, not icloud.com in a window.</p>

<p align="center">Drive and Photos as real folders · No Skykeep servers · Free and open source</p>

<p align="center">
  <a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest"><strong>Download</strong></a> ·
  <a href="#install">Install</a> ·
  <a href="#how-its-built">How it works</a> ·
  <a href="#is-skykeep-safe-to-use-with-my-apple-account">Is it safe?</a>
</p>

<p align="center">
  <a href="ARCHITECTURE.md"><img src="https://img.shields.io/badge/built_with-Rust-2f9bff?style=flat-square&labelColor=1c1c1e&color=2f9bff&logo=rust&logoColor=white" alt="Built with Rust"></a>
  <a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest"><img src="https://img.shields.io/github/v/release/YashwanthKamireddi/Skykeep?style=flat-square&labelColor=1c1c1e&color=2f9bff&label=release" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2f9bff?style=flat-square&labelColor=1c1c1e&color=2f9bff" alt="GPL-3.0 license"></a>
</p>

<p align="center"><a href="https://apps.microsoft.com/detail/9P6B042JNK54"><img src="https://get.microsoft.com/images/en-us%20dark.svg" alt="Get it from Microsoft" height="48"></a>&nbsp;&nbsp;<a href="https://snapcraft.io/skykeep"><img src="https://snapcraft.io/static/images/badges/en/snap-store-black.svg" alt="Get it from the Snap Store" height="48"></a>&nbsp;&nbsp;<a href="https://apps.obtainium.imranr.dev/redirect?r=obtainium://add/https://github.com/YashwanthKamireddi/Skykeep"><img src="https://raw.githubusercontent.com/ImranR98/Obtainium/main/assets/graphics/badge_obtainium.png" alt="Get it on Obtainium, for Android" height="48"></a></p>

<p align="center"><a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-android.apk">Android APK</a> · <a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-x64-setup.exe">Windows installer</a> · <a href="#install">Linux: .deb, .rpm, AppImage, Arch, Fedora</a></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/hero-anim-dark.webp">
    <source media="(prefers-color-scheme: light)" srcset="docs/media/hero-anim-light.webp">
    <img src="docs/media/hero-anim-light.webp" width="838" alt="Skykeep's Home with its six apps; Notes, Reminders, Calendar, Contacts, Drive and Photos each open from their card in a window of their own">
  </picture>
</p>

<p align="center"><sub>An independent app for iCloud, not made or endorsed by Apple.</sub></p>

## Is Skykeep safe to use with my Apple Account?

Short answer: it runs only on your machine, it's open source, and it only talks to Apple (plus calendar servers you add yourself, and GitHub to check for updates). There's no Skykeep server, account or analytics.

The longer answers people usually want:

**How does sign-in work?** The same way icloud.com does: your Apple Account password, then a code you approve on your iPhone. I rebuilt Apple's SRP sign-in in Rust, so the password itself is never sent over the network. Skykeep proves it to Apple instead.

**Does it keep my password?** Yes, in your system keyring (Windows Credential Manager, GNOME Keyring or KWallet, the Android Keystore) and nowhere else. Apple ends web sessions every few days, and this is how Skykeep signs back in without asking you again. Signing out deletes it.

**Can it send my data anywhere else?** No. The engine's DNS resolver won't look up any host that isn't Apple's. A calendar server you add gets its own connection, locked to that server.

**Is it official?** No. Skykeep is an independent open-source project that uses the same web services icloud.com uses.

**Could it get my account locked?** It's built not to. A refused password makes it wait longer before each new try, that wait survives restarts, and it stops as soon as Apple says an account is locked or rate-limited.

**What if Apple changes something?** Syncing can pause until I ship an update. Your library is on your disk, so the apps keep opening in the meantime.

**What's stored on my computer?** Your library, in a folder only your user can read. If you want it encrypted at rest, turn on BitLocker (Windows) or LUKS (Linux).

**What if you stop working on it?** It's GPL-3.0, your data is in plain local files, and Settings › Export a Copy gives you everything in standard formats.

**How do I know the downloads match the code?** Every release is built by GitHub Actions in this repo, with SHA-256 checksums, and updates are signature-checked. The Microsoft Store build is signed by Microsoft.

[SECURITY.md](.github/SECURITY.md) links each of these to the code.

## Why I built this

I use an iPhone, I don't own a Mac, and my computer runs Linux. icloud.com kept signing me out, and every "iCloud for Linux" app I found was the website in a window. So I started writing a real client on 12 September 2026: one that keeps your library locally, stays signed in, works with no connection and puts Drive and Photos in your file manager. Skykeep is that client.

## Six apps

Each app has its own icon in your launcher and Start menu and a window of its own, in sync with your iPhone, iPad and Mac. Calendar also shows Nextcloud and other CalDAV calendars beside iCloud's. Click a picture to see it full size.

<table>
  <tr>
    <td width="50%" valign="top"><p align="center"><img src="docs/media/icons/notes.png" width="64" alt=""><br><b>Skykeep Notes</b></p><a href="docs/media/notes-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/notes-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/notes-light.webp"><img src="docs/media/notes-light.webp" alt="Notes with folders, pinned notes and a trip note"></picture></a></td>
    <td width="50%" valign="top"><p align="center"><img src="docs/media/icons/reminders.png" width="64" alt=""><br><b>Skykeep Reminders</b></p><a href="docs/media/reminders-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/reminders-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/reminders-light.webp"><img src="docs/media/reminders-light.webp" alt="Reminders with lists, sections and subtasks"></picture></a></td>
  </tr>
  <tr>
    <td width="50%" valign="top"><p align="center"><img src="docs/media/icons/calendar.png" width="64" alt=""><br><b>Skykeep Calendar</b></p><a href="docs/media/calendar-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/calendar-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/calendar-light.webp"><img src="docs/media/calendar-light.webp" alt="Calendar in week view"></picture></a></td>
    <td width="50%" valign="top"><p align="center"><img src="docs/media/icons/contacts.png" width="64" alt=""><br><b>Skykeep Contacts</b></p><a href="docs/media/contacts-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/contacts-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/contacts-light.webp"><img src="docs/media/contacts-light.webp" alt="A full contact card"></picture></a></td>
  </tr>
  <tr>
    <td width="50%" valign="top"><p align="center"><img src="docs/media/icons/drive.png" width="64" alt=""><br><b>Skykeep Drive</b></p><a href="docs/media/drive-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/drive-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/drive-light.webp"><img src="docs/media/drive-light.webp" alt="An iCloud Drive folder in grid view"></picture></a></td>
    <td width="50%" valign="top"><p align="center"><img src="docs/media/icons/photos.png" width="64" alt=""><br><b>Skykeep Photos</b></p><a href="docs/media/photos-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/photos-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/photos-light.webp"><img src="docs/media/photos-light.webp" alt="The photo library by month"></picture></a></td>
  </tr>
</table>

## On Android

Reminders, Notes, Photos and iCloud Drive as apps, and your iCloud contacts and calendars inside Android's own Contacts and Calendar, synced both ways. iCloud Drive also appears in the Files app. Same engine as the desktop, offline-first, connecting only to Apple (and to GitHub once a day, for its own updates).

<p align="center">
  <a href="docs/media/android/home-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/home-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/home-light.webp"><img src="docs/media/android/home-light.webp" width="260" alt="Home: the account and each service syncing"></picture></a>
  <a href="docs/media/android/notes-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/notes-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/notes-light.webp"><img src="docs/media/android/notes-light.webp" width="260" alt="Notes, pinned first"></picture></a>
  <a href="docs/media/android/photos-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/photos-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/photos-light.webp"><img src="docs/media/android/photos-light.webp" width="260" alt="The photo library by month"></picture></a>
</p>

[Get it on Obtainium](https://apps.obtainium.imranr.dev/redirect?r=obtainium://add/https://github.com/YashwanthKamireddi/Skykeep) · [Download the APK](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-android.apk) · Android 10 or newer, 64-bit ARM

## Beyond the apps

**Real folders.** iCloud Drive and Photos are real folders in File Explorer and in Linux file managers, with thumbnails before anything downloads. Saves from Word, Excel, Obsidian, KeePass and the other programs in [docs/drive-saves.md](docs/drive-saves.md) go into the same iCloud file, keeping its version history; that page says how each is tested.

**Send to iPhone.** Right-click any file in your file manager and choose Send to iPhone: photos land in Photos, documents in Files, wherever the phone is. Nothing to install on the iPhone.

**Alerts with every window closed.** Skykeep can start in the tray at login, so reminder and event alerts ring when your phone would.

**Back up iCloud.** Every original photo and video, and all of iCloud Drive, copied to a folder or drive you choose and kept current. Changed files keep their earlier version, and a backup never deletes.

**Use it from other programs.** Launchers, status bars and scripts can read today's reminders, upcoming events, notes and contacts as JSON, and add reminders, events and notes, through the `skykeep` command. See [docs/cli.md](docs/cli.md). On Linux, desktop shells and widgets can also show Calendar and Reminders over D-Bus and hear when they change, with nothing to poll: see [docs/dbus.md](docs/dbus.md).

## How it's built

A Rust engine with a light Tauri window on top. One codebase covers Windows and Linux on x86 and ARM, and the Android app runs the same engine.

- Every screen reads a local SQLite library, never the network, so it opens instantly, online or not.
- Changes from your iPhone come in over Apple's own push channel. Nothing polls, and the engine idles under 0.1% of one CPU core.
- Big lists only draw what's on screen. Tens of thousands of notes, reminders, files or contacts scroll smoothly, and Photos opens a 20,000-photo month in under a second.
- Your edits show immediately and go out through an outbox: in order, held while offline, safe to send twice.
- Notes merge with Apple's own CRDT, so typing on two devices at once keeps both edits.
- Each release runs 1,700+ Rust tests and gets installed and launched on Ubuntu, Debian, Mint, Fedora, openSUSE, Arch and Windows before it goes out.

[ARCHITECTURE.md](ARCHITECTURE.md) has the full tour.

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

## Official downloads

Skykeep comes only from the links above. The AUR packages are community-maintained builds of these releases. Windows builds: free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/), as the [Code signing policy](CODE_SIGNING_POLICY.md) describes. The Android APK is signed with this certificate (SHA-256):

```
61:0A:64:50:6D:95:DA:6C:CE:75:FF:0E:40:B8:59:02:FA:41:E4:0D:00:1B:BA:87:BF:40:70:FE:CB:F2:3A:FB
```

## Sign in

Sign in with your Apple Account and approve it on your iPhone, iPad or Mac, as for icloud.com. Each app fills in as your library arrives.

Using Advanced Data Protection? Turn on **Access iCloud Data on the Web** first (iPhone: Settings, your name, iCloud).

## Questions

<details>
<summary>Is there an iCloud app for Linux? How do I use Apple Notes on Linux?</summary>

Install Skykeep (see [Install](#install)) and sign in with your Apple Account. Apple makes no iCloud app for Linux; Skykeep gives you Notes, Reminders, Calendar, Contacts, iCloud Drive and Photos as apps of their own there, kept on your computer and in sync with your iPhone. iCloud Drive and Photos also appear as folders in your file manager.
</details>

<details>
<summary>Can I use iCloud Drive on Linux? How do I mount iCloud Drive?</summary>

Yes. Skykeep Drive browses, previews, uploads and downloads your iCloud Drive, and iCloud Drive is also a real folder in your file manager: everything shows at once, a file downloads when you open it, and what you save there goes to iCloud Drive.
</details>

<details>
<summary>How do I sync iCloud Calendar and Contacts on Linux?</summary>

Skykeep Calendar shows and edits your iCloud calendars from day to year view, with Nextcloud and other CalDAV calendars beside them, and event and reminder alerts ring even with every window closed. Skykeep Contacts edits every field, imports vCard and CSV files and exports vCard. Both stay in sync with your iPhone, and both also work on Windows.
</details>

<details>
<summary>How do I get iCloud Photos on Windows?</summary>

Install Skykeep from the [Microsoft Store](https://apps.microsoft.com/detail/9P6B042JNK54) and open Skykeep Photos: your library by month, albums, the Shared Library, Live Photos and videos. Pictures from your PC can be added to iCloud Photos too. Photos is also a folder in File Explorer, with thumbnails before anything downloads, and Back up iCloud copies every original to a folder or drive you choose. It works the same on Linux.
</details>

<details>
<summary>How do I download all my iCloud Photos to my computer?</summary>

Turn on **Back up iCloud** in Skykeep and choose a folder or drive: every original photo and video, and all of iCloud Drive if you like, is copied there and kept up to date as your iPhone adds more. Changed files keep their earlier version, and a backup never deletes anything. It works on Linux and Windows.
</details>

<details>
<summary>Is there an Apple Notes app for Windows 11? Can I use Apple Reminders on Windows?</summary>

Yes. Apple's own iCloud for Windows has no Notes or Reminders app; Skykeep has both, with checklists, tables, smart lists and alerts, alongside Calendar, Contacts, iCloud Drive and Photos. Get it from the Microsoft Store or the installer on the [releases page](https://github.com/YashwanthKamireddi/Skykeep/releases/latest).
</details>

<details>
<summary>Is there an Apple Notes or iCloud app for Android? How do I get Apple Reminders and iCloud Photos on Android?</summary>

Apple makes no iCloud app for Android; Skykeep is one. Install it with [Obtainium](https://apps.obtainium.imranr.dev/redirect?r=obtainium://add/https://github.com/YashwanthKamireddi/Skykeep) or the [APK](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-android.apk) and sign in with your Apple Account. Notes (locked notes too), Reminders, Photos and iCloud Drive open as apps; your iCloud contacts and calendars appear in Android's own Contacts and Calendar, synced both ways with your iPhone.
</details>

<details>
<summary>How is this different from iCloud for Windows?</summary>

iCloud for Windows brings Photos and iCloud Drive to File Explorer, and Calendar and Contacts through Outlook. Skykeep has Notes and Reminders too, all six as apps of their own in your launcher, works offline, and runs on Linux as well.
</details>

<details>
<summary>Is Skykeep free?</summary>

Yes. Skykeep is free and open source under the GPL-3.0, with no Skykeep account, no subscription, no ads and no analytics.
</details>

<details>
<summary>Why does it need my Apple Account password?</summary>

Notes, Reminders, Drive and Photos open only to a full sign-in with two-factor, as on icloud.com. Skykeep proves your password with SRP instead of sending it, and keeps it in your system keyring; signing out erases it.
</details>

<details>
<summary>How do I report a problem?</summary>

In Skykeep, open Settings › Software Update › Report a Problem (on Android: Settings › About). Say what went wrong, and if you can, turn on recording while you make it happen again. Skykeep saves a zip to `Downloads/Skykeep` (on Android it hands it to the share sheet) and opens a bug report with your details filled in; drag the zip into it. The zip holds your Skykeep version and system, recent crash notes, and the log of the addresses Skykeep asked with Apple's answer codes. Your name, email and file names are taken out, and passwords, tokens and your library's contents are never in it. You can read every file before it is saved, and nothing is sent until you post it.

If Skykeep won't open at all, it leaves `Skykeep crash <date>.txt` in `Downloads/Skykeep`. Attach that to a [bug report](https://github.com/YashwanthKamireddi/Skykeep/issues/new?template=bug_report.yml).
</details>

## Contributing

Bug reports, packaging for your distro, design ideas and code are all welcome. [CONTRIBUTING.md](.github/CONTRIBUTING.md) has the setup and a map of the code, and [Discussions](https://github.com/YashwanthKamireddi/Skykeep/discussions) is the place for questions and ideas. Security problems go to a [private report](https://github.com/YashwanthKamireddi/Skykeep/security/advisories/new).

## License

Skykeep is free and open source under the [GPL-3.0](LICENSE).

Copyright (C) 2026 Yashwanth Kamireddi. Skykeep is an independent app, not made or endorsed by Apple Inc. Apple, iCloud, iPhone, iPad and Mac are trademarks of Apple Inc., registered in the U.S. and other countries and regions.
