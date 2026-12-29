<p align="center">
  <img src="docs/media/icons/logo.png" alt="Skykeep-Logo" width="96" height="96">
</p>

<h1 align="center">Skykeep</h1>

<p align="center"><strong>Die iCloud deines iPhone, auf Windows, Linux und Android.</strong><br>Notizen, Erinnerungen, Kalender, Kontakte, iCloud Drive und Fotos als native Apps, auf deinem Gerät gespeichert und in beide Richtungen mit deinem iPhone, iPad und Mac synchronisiert.</p>

<p align="center"><a href="README.md">English</a> · <a href="README.es.md">Español</a> · <strong>Deutsch</strong> · <a href="README.id.md">Bahasa Indonesia</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a></p>

<p align="center">
  <a href="ARCHITECTURE.md"><img src="https://img.shields.io/badge/built_with-Rust-2f9bff?style=flat-square&labelColor=1c1c1e&color=2f9bff&logo=rust&logoColor=white" alt="Mit Rust gebaut"></a>
  <a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest"><img src="https://img.shields.io/github/v/release/YashwanthKamireddi/Skykeep?style=flat-square&labelColor=1c1c1e&color=2f9bff&label=release" alt="Neueste Version"></a>
  <a href="https://github.com/YashwanthKamireddi/Skykeep/releases"><img src="https://img.shields.io/github/downloads/YashwanthKamireddi/Skykeep/total?style=flat-square&labelColor=1c1c1e&color=2f9bff&label=downloads" alt="Downloads"></a>
  <a href="#installation"><img src="https://img.shields.io/badge/platforms-Windows%20%C2%B7%20Linux%20%C2%B7%20Android-2f9bff?style=flat-square&labelColor=1c1c1e" alt="Windows, Linux und Android"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2f9bff?style=flat-square&labelColor=1c1c1e" alt="GPL-3.0-Lizenz"></a>
</p>

<p align="center"><a href="https://apps.microsoft.com/detail/9P6B042JNK54"><img src="docs/media/badges/windows.svg" alt="Für Windows laden (Microsoft Store)" height="52"></a>&nbsp;<a href="#linux"><img src="docs/media/badges/linux.svg" alt="Für Linux laden" height="52"></a>&nbsp;<a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-android.apk"><img src="docs/media/badges/android.svg" alt="Für Android laden" height="52"></a></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/hero-anim-dark.webp">
    <source media="(prefers-color-scheme: light)" srcset="docs/media/hero-anim-light.webp">
    <img src="docs/media/hero-anim-light.webp" width="838" alt="Die Übersicht von Skykeep mit seinen sechs Apps; Notizen, Erinnerungen, Kalender, Kontakte, Drive und Fotos öffnen sich jeweils aus ihrer Karte in einem eigenen Fenster">
  </picture>
</p>

## Sechs Apps, eine Bibliothek

Jede App hat ihr eigenes Fenster und Symbol und liest eine Bibliothek auf deinem Computer. Sie öffnet sich sofort und funktioniert auch offline.

<table>
<tr>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/notes.png" width="24" height="24" alt="">&nbsp;Notizen</h3>
Ordner, Tags, Checklisten, Tabellen, Bilder und gesperrte Notizen.

<a href="docs/media/notes-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/notes-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/notes-light.webp"><img src="docs/media/notes-light.webp" width="410" alt="Notizen: Ordner, angeheftete Notizen und eine Notiz mit Tag, Link, Bild, Checkliste und Tabelle"></picture></a>
</td>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/reminders.png" width="24" height="24" alt="">&nbsp;Erinnerungen</h3>
Listen, Abschnitte, Unteraufgaben, Markierungen, Tags und intelligente Listen.

<a href="docs/media/reminders-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/reminders-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/reminders-light.webp"><img src="docs/media/reminders-light.webp" width="410" alt="Erinnerungen: eine Liste mit Abschnitten, Unteraufgaben, Markierungen und Tags, daneben die intelligenten Listen"></picture></a>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/calendar.png" width="24" height="24" alt="">&nbsp;Kalender</h3>
Vom Tag bis zum Jahr, mit Erinnerungen und CalDAV-Accounts.

<a href="docs/media/calendar-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/calendar-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/calendar-light.webp"><img src="docs/media/calendar-light.webp" width="410" alt="Kalender: eine Woche mit vier Kalendern, einer ganztägigen Reise, einem Geburtstag und Erinnerungen"></picture></a>
</td>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/contacts.png" width="24" height="24" alt="">&nbsp;Kontakte</h3>
Jedes Feld, Listen, Fotos und verwandte Namen.

<a href="docs/media/contacts-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/contacts-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/contacts-light.webp"><img src="docs/media/contacts-light.webp" width="410" alt="Kontakte: eine vollständige Karte mit Fotos, Listen und verwandten Namen"></picture></a>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/drive.png" width="24" height="24" alt="">&nbsp;iCloud Drive</h3>
Miniaturansichten und ein echter Ordner auf deinem Computer.

<a href="docs/media/drive-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/drive-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/drive-light.webp"><img src="docs/media/drive-light.webp" width="410" alt="iCloud Drive: ein Ordner in der Rasteransicht mit Miniaturen von Bildern und Dokumenten"></picture></a>
</td>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/photos.png" width="24" height="24" alt="">&nbsp;Fotos</h3>
Die ganze Mediathek, jedes Foto in voller Größe.

<a href="docs/media/photos-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/photos-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/photos-light.webp"><img src="docs/media/photos-light.webp" width="410" alt="Fotos: die Mediathek nach Monaten, mit Videos, Favoriten und Alben"></picture></a>
</td>
</tr>
</table>

## Und dazu

- **Echte Ordner.** iCloud Drive und Fotos erscheinen im Datei-Explorer und in Linux-Dateimanagern, und was du in Word, Excel, Obsidian oder KeePass speicherst, landet in derselben iCloud-Datei.
- **Immer synchron.** Änderungen kommen über Apples eigenen Push-Kanal, deine Bearbeitungen erscheinen sofort und werden der Reihe nach gesendet, sobald du wieder online bist.
- **Hinweise ohne offenes Fenster.** Hinweise für Erinnerungen und Termine kommen aus dem Infobereich, wie auf deinem Telefon.
- **Eine Suche.** Finde alles in allen Apps auf einmal.
- **iCloud sichern.** Jedes Originalfoto und -video und das ganze iCloud Drive, kopiert in einen Ordner oder auf ein Laufwerk deiner Wahl und laufend aktuell gehalten.
- **An iPhone senden.** Rechtsklick auf eine beliebige Datei, und sie geht an dein Telefon.
- **Verbindungen.** KI-Apps, die MCP unterstützen, wie Claude, können deine Notizen, Erinnerungen und Kalender lesen und ändern, mit deiner Zustimmung für alles, was sie teilen.
- **Skriptfähig.** Ein [`skykeep`-Befehl](docs/cli.md) für Launcher, Statusleisten und Skripte.

## Auf Android

Notizen, Erinnerungen, Kalender, Fotos und iCloud Drive als Apps, und deine Kontakte und Kalender auch in Androids eigenen Kontakten und Kalender.

<p align="center">
  <a href="docs/media/android/notes-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/notes-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/notes-light.webp"><img src="docs/media/android/notes-light.webp" width="260" alt="Notizen, angeheftete zuerst"></picture></a>
  <a href="docs/media/android/calendar-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/calendar-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/calendar-light.webp"><img src="docs/media/android/calendar-light.webp" width="260" alt="Kalender: der Monat, darunter die Termine des Tages"></picture></a>
  <a href="docs/media/android/photos-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/photos-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/photos-light.webp"><img src="docs/media/android/photos-light.webp" width="260" alt="Die Fotomediathek nach Monaten"></picture></a>
</p>

## Datenschutz und Sicherheit

Skykeep läuft nur auf deinen Geräten und spricht nur mit Apple, dazu mit Kalender- oder Kontaktservern, die du selbst hinzufügst, und mit GitHub für die eigenen Updates. Es gibt keine Skykeep-Server, keine Konten und keine Analysen. Du meldest dich genau wie auf icloud.com an, deine Sitzung bleibt im Schlüsselbund des Systems, und jede Version wird öffentlich mit GitHub Actions gebaut. Mehr dazu in den [häufigen Fragen](docs/faq.md#is-skykeep-safe-to-use-with-my-apple-account) (auf Englisch), [PRIVACY.md](PRIVACY.md) und [SECURITY.md](.github/SECURITY.md).

## Installation

### Windows

Windows 10 (Version 2004 oder neuer) und Windows 11, auf x64 und ARM.

- **[Microsoft Store](https://apps.microsoft.com/detail/9P6B042JNK54)** (empfohlen): von Microsoft signiert und vom Store aktualisiert.
- **Installer:** [x64](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-x64-setup.exe) · [ARM64](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-arm64-setup.exe) · [MSI](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-x64.msi) für verwaltete Installationen. Der Installer hält Skykeep aktuell.

### Linux

Aus einem Store, der Skykeep aktuell hält:

| Store | Befehl |
|---|---|
| [Snap Store](https://snapcraft.io/skykeep) | `sudo snap install skykeep && sudo snap connect skykeep:password-manager-service` |
| Fedora und Fedora Asahi (COPR) | `sudo dnf copr enable yashonfed/skykeep && sudo dnf install skykeep` |
| Arch (AUR) | `yay -S skykeep` |

Oder ein Paket aus der [neuesten Version](https://github.com/YashwanthKamireddi/Skykeep/releases/latest):

| Format | x86_64 | ARM64 | Installation |
|---|---|---|---|
| `.deb` (Ubuntu, Debian, Mint) | [laden](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-amd64.deb) | [laden](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-arm64.deb) | `sudo apt install ./Skykeep-linux-amd64.deb` |
| `.rpm` (Fedora, openSUSE) | [laden](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-x86_64.rpm) | [laden](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-aarch64.rpm) | `sudo dnf install ./Skykeep-linux-x86_64.rpm` |
| AppImage (jede Distribution) | [laden](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-x86_64.AppImage) | | `chmod +x Skykeep-linux-x86_64.AppImage && ./Skykeep-linux-x86_64.AppImage` |

Die AppImage aktualisiert sich selbst. Ein `.deb` oder `.rpm` meldet sich, wenn eine neue Version da ist; installiere sie einfach über die alte.

<details>
<summary>Hinweise für Ubuntu, Fedora, openSUSE und Arch</summary>

- **Snap:** Der zweite Befehl lässt Skykeep dich über den Schlüsselbund angemeldet halten.
- **AppImage unter Ubuntu:** braucht einmalig `libfuse2t64` (`libfuse2` unter 22.04).
- **iPhone-Fotos (HEIC) unter Fedora und openSUSE:** Diese Distributionen liefern den Decoder aus Patentgründen nicht mit. Unter Fedora RPM Fusion aktivieren und `sudo dnf install libheif-freeworld` ausführen; unter openSUSE Packman hinzufügen und `libheif1` installieren.
- **openSUSE Tumbleweed:** `sudo zypper install --allow-unsigned-rpm ./Skykeep-linux-x86_64.rpm`
- **Arch:** Für Drive und Fotos als Ordner zusätzlich `sudo pacman -S fuse3`.
</details>

### Android

Android 10 oder neuer, 64-Bit-ARM. Installiere sie mit [Obtainium](https://apps.obtainium.imranr.dev/redirect?r=obtainium://add/https://github.com/YashwanthKamireddi/Skykeep), das sie aktuell hält, oder lade die [APK](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-android.apk).

### Anmelden

Melde dich mit deinem Apple Account an und bestätige auf deinem iPhone, iPad oder Mac, wie bei icloud.com. Du nutzt den erweiterten Datenschutz? Schalte vorher **Auf iCloud-Daten im Web zugreifen** ein (iPhone: Einstellungen › dein Name › iCloud).

## Für Entwickler

Skykeep ist eine Rust-Engine mit einem schlanken [Tauri](https://tauri.app)-Fenster darüber. Ein Code deckt Windows und Linux auf x86 und ARM ab, und die Android-App nutzt dieselbe Engine über UniFFI. Architektur, Build und Mitarbeit stehen in der [englischen README](README.md#how-its-built), in [ARCHITECTURE.md](ARCHITECTURE.md) und [CONTRIBUTING.md](.github/CONTRIBUTING.md). Fehlerberichte, Pakete für deine Distribution, Designideen und Code sind willkommen; Fragen und Ideen gehören in die [Discussions](https://github.com/YashwanthKamireddi/Skykeep/discussions), Sicherheitsprobleme in einen [privaten Bericht](https://github.com/YashwanthKamireddi/Skykeep/security/advisories/new).

## Lizenz

Skykeep ist freie Open-Source-Software unter der [GPL-3.0](LICENSE). Windows-Versionen folgen der [Richtlinie zur Codesignierung](CODE_SIGNING_POLICY.md).

Copyright (C) 2026 Yashwanth Kamireddi. Skykeep ist eine unabhängige App, nicht von Apple Inc. hergestellt oder unterstützt. Apple, iCloud, iPhone, iPad und Mac sind Marken von Apple Inc., eingetragen in den USA und weiteren Ländern und Regionen. Der Android-Roboter wurde aus einem von Google erstellten und geteilten Werk übernommen und wird gemäß der Creative-Commons-3.0-Lizenz „Namensnennung“ verwendet. Tux wurde von Larry Ewing mit The GIMP gezeichnet.
