# Skykeep FAQ

Answers to the questions people ask most. For anything else, ask in [Discussions](https://github.com/YashwanthKamireddi/Skykeep/discussions).

## Is Skykeep safe to use with my Apple Account?

Short answer: it runs only on your machine, it's open source, and it only talks to Apple (plus calendar servers you add yourself, and GitHub to check for updates). There's no Skykeep server, account or analytics.

The longer answers people usually want:

**How does sign-in work?** The same way icloud.com does: your Apple Account password, then a code from your iPhone or a text message. I rebuilt Apple's SRP sign-in in Rust, so the password itself is never sent over the network. Skykeep proves it to Apple instead.

**Does it keep my password?** Yes, in your system keyring (Windows Credential Manager, GNOME Keyring or KWallet, the Android Keystore) and nowhere else. Apple ends web sessions every few days, and this is how Skykeep signs back in without asking you again. Signing out deletes it. Prefer it isn't kept? Untick Remember password as you sign in, or turn it off in Settings › Privacy; Skykeep then asks for it when Apple ends the session.

**Can it send my data anywhere else?** No. The engine's DNS resolver won't look up any host that isn't Apple's. A calendar server you add gets its own connection, locked to that server. The one exception is yours to make: an AI app you add in Connections can read what you let it, and may send that to the company behind it.

**Is it official?** No. Skykeep is an independent open-source project that uses the same web services icloud.com uses.

**Could it get my account locked?** It's built not to. A refused password makes it wait longer before each new try, that wait survives restarts, and it stops as soon as Apple says an account is locked or rate-limited.

**Will a large photo library run into Apple's limits?** Backup downloads three files at a time. When Apple refuses one or the connection drops, it stops, and two minutes later carries on where it left off.

**Can it delete my files by mistake?** Back up iCloud only copies: it never deletes anything, and a photo you delete in iCloud stays in the backup. The iCloud Drive folder works as it does on a Mac: delete a file there and it's deleted from iCloud too, where Recently Deleted keeps it for 30 days.

**What if Apple changes something?** Syncing can pause until I ship an update. Your library is on your disk, so the apps keep opening in the meantime.

**What's stored on my computer?** Your library, in a folder only your user can read. If you want it encrypted at rest, turn on BitLocker (Windows) or LUKS (Linux).

**What if you stop working on it?** It's GPL-3.0, your data is in plain local files, and Settings › Export a Copy gives you everything in standard formats.

**How do I know the downloads match the code?** Every release is built by GitHub Actions in this repo, with SHA-256 checksums, and updates are signature-checked. The Microsoft Store build is signed by Microsoft.

[SECURITY.md](../.github/SECURITY.md) links each of these to the code.

## Sign in

Sign in with your Apple Account and approve it on your iPhone, iPad or Mac, as for icloud.com. Each app fills in as your library arrives.

Using Advanced Data Protection? Turn on **Access iCloud Data on the Web** first (iPhone: Settings, your name, iCloud).

## More questions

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

Skykeep Calendar shows and edits your iCloud calendars from day to year view, with Nextcloud and other CalDAV calendars beside them, and event and reminder alerts ring even with every window closed, from the tray. Skykeep Contacts edits every field, imports vCard and CSV files and exports vCard. Both stay in sync with your iPhone, and both also work on Windows.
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

In Skykeep, open Settings › Software Update › Report a Problem (on Android: Settings › About). Say what went wrong, and if you can, turn on recording while you make it happen again. Skykeep saves a zip to `Downloads/Skykeep` (on Android it hands it to the share sheet) and opens a bug report with your details filled in; drag the zip into it. The zip holds your Skykeep version and system, recent crash notes, and the log of the addresses Skykeep asked with Apple's answer codes. Your name, email and file names are taken out, and passwords, tokens and your library are left out. You can read every file before it is saved, and nothing is sent until you post it.

If Skykeep won't open at all, it leaves `Skykeep crash <date>.txt` in `Downloads/Skykeep`. Attach that to a [bug report](https://github.com/YashwanthKamireddi/Skykeep/issues/new?template=bug_report.yml).
</details>

<details>
<summary>How do I remove Skykeep completely?</summary>

First sign out in Skykeep's settings and choose to remove the copy from this computer: that deletes your library, your session and your password from it. Then uninstall Skykeep as you installed it. Nothing is deleted from iCloud.
</details>

## What else it does

**Real folders.** iCloud Drive and Photos are real folders in File Explorer and in Linux file managers, with thumbnails before anything downloads. Saves from Word, Excel, Obsidian, KeePass and the other programs in [docs/drive-saves.md](drive-saves.md) go into the same iCloud file, keeping its version history; that page says how each is tested.

**Send to iPhone.** Right-click any file in your file manager and choose Send to iPhone: photos land in Photos, documents in Files, wherever the phone is. Nothing to install on the iPhone.

**Alerts with every window closed.** Skykeep can start in the tray at login, so reminder and event alerts ring when your phone would. GNOME shows no tray by itself (Ubuntu adds one): there, add the AppIndicator extension or keep a window open.

**Back up iCloud.** Every original photo and video, and all of iCloud Drive, copied to a folder or drive you choose and kept current. Changed files keep their earlier version, and a backup never deletes.

**Use it from other programs.** Launchers, status bars and scripts can read today's reminders, upcoming events, notes and contacts as JSON, and add reminders, events and notes, through the `skykeep` command. See [docs/cli.md](cli.md).
