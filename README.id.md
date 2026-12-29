<p align="center">
  <img src="docs/media/icons/logo.png" alt="Logo Skykeep" width="96" height="96">
</p>

<h1 align="center">Skykeep</h1>

<p align="center"><strong>iCloud iPhone Anda di Windows, Linux dan Android.</strong><br>Catatan, Pengingat, Kalender, Kontak, iCloud Drive dan Foto iCloud sebagai aplikasi native, tersimpan di perangkat Anda dan tersinkron dua arah dengan iPhone, iPad dan Mac.</p>

<p align="center"><a href="README.md">English</a> · <a href="README.es.md">Español</a> · <a href="README.de.md">Deutsch</a> · <strong>Bahasa Indonesia</strong> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a></p>

<p align="center">
  <a href="ARCHITECTURE.md"><img src="https://img.shields.io/badge/built_with-Rust-2f9bff?style=flat-square&labelColor=1c1c1e&color=2f9bff&logo=rust&logoColor=white" alt="Dibuat dengan Rust"></a>
  <a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest"><img src="https://img.shields.io/github/v/release/YashwanthKamireddi/Skykeep?style=flat-square&labelColor=1c1c1e&color=2f9bff&label=release" alt="Rilis terbaru"></a>
  <a href="https://github.com/YashwanthKamireddi/Skykeep/releases"><img src="https://img.shields.io/github/downloads/YashwanthKamireddi/Skykeep/total?style=flat-square&labelColor=1c1c1e&color=2f9bff&label=unduhan" alt="Unduhan"></a>
  <a href="#instalasi"><img src="https://img.shields.io/badge/platforms-Windows%20%C2%B7%20Linux%20%C2%B7%20Android-2f9bff?style=flat-square&labelColor=1c1c1e" alt="Windows, Linux dan Android"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2f9bff?style=flat-square&labelColor=1c1c1e&color=2f9bff" alt="Lisensi GPL-3.0"></a>
</p>

<p align="center"><a href="https://apps.microsoft.com/detail/9P6B042JNK54"><img src="docs/media/badges/windows.svg" alt="Unduh untuk Windows (Microsoft Store)" height="52"></a>&nbsp;<a href="#linux"><img src="docs/media/badges/linux.svg" alt="Unduh untuk Linux" height="52"></a>&nbsp;<a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-android.apk"><img src="docs/media/badges/android.svg" alt="Unduh untuk Android" height="52"></a></p>

<p align="center"><a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest">Unduh</a> · <a href="#instalasi">Instalasi</a> · <a href="docs/faq.md">FAQ</a> · <a href="#cara-ia-dibangun">Cara ia dibangun</a> · <a href="#bangun-dari-sumber">Bangun dari sumber</a></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/hero-anim-dark.webp">
    <source media="(prefers-color-scheme: light)" srcset="docs/media/hero-anim-light.webp">
    <img src="docs/media/hero-anim-light.webp" width="838" alt="Beranda Skykeep dengan enam aplikasinya; Catatan, Pengingat, Kalender, Kontak, Drive dan Foto masing-masing terbuka dari kartunya di jendela tersendiri">
  </picture>
</p>

## Enam aplikasi, satu pustaka

Setiap aplikasi punya jendela dan ikon launchers sendiri dan membaca pustaka di komputer Anda, sehingga terbuka instan dan bekerja offline.

<table>
<tr>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/notes.png" width="24" height="24" alt="">&nbsp;Catatan</h3>
Folder, tag, checklist, tabel, gambar dan catatan terkunci.

<a href="docs/media/notes-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/notes-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/notes-light.webp"><img src="docs/media/notes-light.webp" width="410" alt="Catatan: folder, catatan yang diapkan, dan catatan dengan tag, tautan, gambar, checklist dan tabel"></picture></a>
</td>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/reminders.png" width="24" height="24" alt="">&nbsp;Pengingat</h3>
Daftar, bagian, subtugas, flag, tag dan daftar cerdas.

<a href="docs/media/reminders-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/reminders-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/reminders-light.webp"><img src="docs/media/reminders-light.webp" width="410" alt="Pengingat: daftar dengan bagian, subtugas, flag dan tag, dengan daftar cerdas di samping"></picture></a>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/calendar.png" width="24" height="24" alt="">&nbsp;Kalender</h3>
Dari hari sampai tahun, dengan pengingat dan akun CalDAV.

<a href="docs/media/calendar-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/calendar-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/calendar-light.webp"><img src="docs/media/calendar-light.webp" width="410" alt="Kalender: seminggu dengan empat kalender, perjalanan sehari penuh, ulang tahun dan pengingat"></picture></a>
</td>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/contacts.png" width="24" height="24" alt="">&nbsp;Kontak</h3>
Setiap field, daftar, foto dan nama terkait.

<a href="docs/media/contacts-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/contacts-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/contacts-light.webp"><img src="docs/media/contacts-light.webp" width="410" alt="Kontak: kartu lengkap dengan foto, daftar dan nama terkait"></picture></a>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/drive.png" width="24" height="24" alt="">&nbsp;iCloud Drive</h3>
Thumbnail, dan folder nyata di komputer Anda.

<a href="docs/media/drive-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/drive-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/drive-light.webp"><img src="docs/media/drive-light.webp" width="410" alt="iCloud Drive: folder dalam tampilan grid dengan thumbnail gambar dan dokumen"></picture></a>
</td>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/photos.png" width="24" height="24" alt="">&nbsp;Foto</h3>
Seluruh pustaka, setiap foto ukuran penuh.

<a href="docs/media/photos-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/photos-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/photos-light.webp"><img src="docs/media/photos-light.webp" width="410" alt="Foto: pustaka per bulan, dengan video, favorit dan album"></picture></a>
</td>
</tr>
</table>

## Di sekitar mereka

- **Folder nyata.** iCloud Drive dan Foto muncul di File Explorer dan manajer file Linux, dan simpanan dari Word, Excel, Obsidian atau KeePass masuk ke file iCloud yang sama.
- **Selalu sinkron.** Perubahan datang lewat kanal push milik Apple, edit Anda langsung muncul, dan dikirim berurutan saat Anda online lagi.
- **iCloud Anda, tersimpan cadangan.** Setiap foto dan video asli, serta seluruh iCloud Drive, disalin ke folder atau drive pilihan Anda dan tetap terkini. Lalu kosongkan ruang iCloud: hanya yang aman tersimpan cadangan yang dihapus.
- **Satu pencarian.** Temukan apa saja di semua aplikasi sekaligus.
- **Pemberitahuan tanpa jendela terbuka.** Pengingat dan jadwal bergetar dari tray, seperti pada ponsel Anda.
- **Kirim ke iPhone.** Klik kanan sebuah file: foto masuk Photos di ponsel, sisanya di Files.
- **Bisa diprogram.** Perintah [`skykeep`](docs/cli.md) untuk launcher, batas status dan skrip.

## Bersama aplikasi AI Anda, kalau mau

Tanyakan kepada Claude, Codex, Cursor, Gemini CLI, VS Code atau LM Studio, "apa yang ada minggu ini?", "tambah kayu bakar ke Cabin Weekend" atau "cari catatan saya tentang danau", dan ia akan bekerja dengan Catatan, Pengingat, Kalender dan Kontak Anda sendiri.

<p align="center"><a href="docs/media/connections-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/connections-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/connections-light.webp"><img src="docs/media/connections-light.webp" width="640" alt="Skykeep meminta persetujuan sebelum perubahan: Claude ingin menambahkan 3 pengingat ke Cabin Weekend, dengan Deny dan Allow"></picture></a></p>

- **Mati sampai Anda tambah aplikasi.** Skykeep tidak punya AI sendiri.
- **Anda yang menentukan.** Pilih apa yang dapat dilihat setiap aplikasi, dan Skykeep bertanya sebelum setiap perubahan kecuali Anda menyebutkan tidak.
- **Tidak ada yang tersembunyi.** Aktivitas menampilkan apa yang dibaca dan diubah setiap aplikasi, dengan Undo untuk perubahannya.
- **Privasi kalau Anda mau.** Dengan LM Studio, model dapat dijalankan di komputer Anda. Aplikasi lain mungkin mengirimkan apa yang dibacanya ke perusahaan di baliknya, dan catatan terkunci tidak pernah dibagikan.

Atur di Settings › Connections, di Windows dan Linux. Ia berbicara MCP, sehingga aplikasi lain yang mendukung juga bisa tersambung.

## Di Android

Enam aplikasi dalam satu aplikasi, dengan pencarian di semua hal, widget layar utama, dan pengingat yang bergetar di ponsel. Kontak dan kalender Anda juga ada di aplikasi bawaan Android.

<p align="center">
  <a href="docs/media/android/notes-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/notes-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/notes-light.webp"><img src="docs/media/android/notes-light.webp" width="260" alt="Catatan, yang diapkan lebih dulu"></picture></a>
  <a href="docs/media/android/calendar-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/calendar-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/calendar-light.webp"><img src="docs/media/android/calendar-light.webp" width="260" alt="Kalender: bulan, dengan peristiwa hari itu di bawahnya"></picture></a>
  <a href="docs/media/android/photos-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/photos-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/photos-light.webp"><img src="docs/media/android/photos-light.webp" width="260" alt="Pustaka foto per bulan"></picture></a>
</p>

## Privasi dan keamanan

Skykeep hanya berjalan di perangkat Anda dan hanya berbicara dengan Apple, plus server kalender atau kontak yang Anda tambahkan dan GitHub untuk pembaruannya sendiri. Tidak ada server, akun atau analitik Skykeep. Anda masuk persis seperti di icloud.com, sesi Anda tetap di keyring sistem, dan setiap rilis dibangun terbuka oleh GitHub Actions. Lebih lanjut di [FAQ](docs/faq.md#is-skykeep-safe-to-use-with-my-apple-account), [PRIVACY.md](PRIVACY.md) dan [SECURITY.md](.github/SECURITY.md).

## Cara ia dibangun

Mesin Rust dengan jendela [Tauri](https://tauri.app) yang ringan di atasnya. Satu basis kode mencakup Windows dan Linux di x86 dan ARM, dan aplikasi Android memakai mesin yang sama melalui UniFFI.

- Setiap layar membaca pustaka SQLite lokal, tidak pernah dari jaringan, sehingga terbuka instan, online atau tidak.
- Perubahan dari iPhone datang lewat kanal push milik Apple. Tidak ada polling, dan mesin berhenti di bawah 0,1% satu inti CPU.
- Edit Anda muncul sekaligus dan keluar lewat outbox: berurutan, ditahan saat offline, dan aman dikirim dua kali.
- Catatan digabung dengan CRDT milik Apple, sehingga mengetik di dua perangkat sekaligus mempertahankan kedua edit.
- Setiap rilis menjalankan 2.000+ uji Rust dan diinstal serta dijalankan di Ubuntu, Debian, Mint, Fedora, openSUSE, Arch dan Windows sebelum diterbitkan.

| Crate | Yang ia lakukan |
|---|---|
| [`quince-core`](crates/quince-core) | Pustaka lokal: SQLite, migrasi dan outbox yang dilewati setiap perubahan |
| [`quince-icloud`](crates/quince-icloud) | Layanan web Apple, satu modul per layanan |
| [`quince-sync`](crates/quince-sync) | Membaca iCloud ke pustaka dan mengirim outbox |
| [`quince-auth`](crates/quince-auth) | Masuk (SRP), kode dua faktor, kunci keamanan dan sesi |
| [`quince-vfs`](crates/quince-vfs) | iCloud Drive dan Foto sebagai folder: FUSE di Linux, Cloud Files di Windows |
| [`quince-connect`](crates/quince-connect) | Koneksi: server MCP untuk aplikasi AI, dengan level akses dan persetujuan |
| [`quince-mobile`](crates/quince-mobile) | Mesin untuk Android, melalui UniFFI |
| [`src-tauri`](src-tauri), [`src`](src) | Aplikasi desktop dan antarmuka React-nya |

[ARCHITECTURE.md](ARCHITECTURE.md) memiliki panduan lengkapnya.

## Instalasi

### Windows

Windows 10 (versi 2004 atau lebih baru) dan Windows 11, di x64 dan ARM.

- **[Microsoft Store](https://apps.microsoft.com/detail/9P6B042JNK54)** (disarankan): ditandatangani Microsoft dan diperbarui oleh Store.
- **Penginstal:** [x64](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-x64-setup.exe) · [ARM64](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-arm64-setup.exe) · [MSI](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-x64.msi) untuk pemasangan terkelola. Penginstal menjaga Skykeep tetap mutakhir.

### Linux

Dari toko, yang menjaga Skykeep tetap mutakhir:

| Toko | Perintah |
|---|---|
| [Snap Store](https://snapcraft.io/skykeep) | `sudo snap install skykeep && sudo snap connect skykeep:password-manager-service` |
| Fedora dan Fedora Asahi (COPR) | `sudo dnf copr enable yashonfed/skykeep && sudo dnf install skykeep` |
| Arch (AUR) | `yay -S skykeep` |

Atau paket file dari [rilis terbaru](https://github.com/YashwanthKamireddi/Skykeep/releases/latest):

| Format | x86_64 | ARM64 | Pemasangan |
|---|---|---|---|
| `.deb` (Ubuntu, Debian, Mint) | [unduh](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-amd64.deb) | [unduh](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-arm64.deb) | `sudo apt install ./Skykeep-linux-amd64.deb` |
| `.rpm` (Fedora, openSUSE) | [unduh](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-x86_64.rpm) | [unduh](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-aarch64.rpm) | `sudo dnf install ./Skykeep-linux-x86_64.rpm` |
| AppImage (distro apa pun) | [unduh](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-x86_64.AppImage) | | `chmod +x Skykeep-linux-x86_64.AppImage && ./Skykeep-linux-x86_64.AppImage` |

AppImage memperbarui diri sendiri. `.deb` atau `.rpm` memberi tahu Anda saat ada versi baru; pasang yang baru di atas yang lama.

<details>
<summary>Catatan untuk Ubuntu, Fedora, openSUSE dan Arch</summary>

- **Snap:** perintah kedua membuat Skykeep tetap masuk lewat keyring Anda.
- **AppImage di Ubuntu:** butuh `libfuse2t64` sekali (`libfuse2` di 22.04).
- **Foto iPhone (HEIC) di Fedora dan openSUSE:** dekoder ini tidak disertakan karena alasan paten. Di Fedora, aktifkan RPM Fusion dan `sudo dnf install libheif-freeworld`; di openSUSE, tambahkan Packman dan pasang `libheif1`.
- **openSUSE Tumbleweed:** `sudo zypper install --allow-unsigned-rpm ./Skykeep-linux-x86_64.rpm`
- **Arch:** untuk Drive dan Foto sebagai folder, juga `sudo pacman -S fuse3`.
</details>

### Android

Android 10 atau lebih baru, ARM 64-bit. Pasang dengan [Obtainium](https://apps.obtainium.imranr.dev/redirect?r=obtainium://add/https://github.com/YashwanthKamireddi/Skykeep), yang menjaganya tetap mutakhir, atau unduh [APK](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-android.apk).

### Masuk

Masuk dengan Apple Account Anda dan sahkan di iPhone, iPad atau Mac, seperti di icloud.com. Memakai Advanced Data Protection? Nyalakan **Access iCloud Data on the Web** lebih dulu (iPhone: Settings, nama Anda, iCloud).

## Bangun dari sumber

```sh
git clone https://github.com/YashwanthKamireddi/Skykeep.git && cd Skykeep
npm ci
scripts/run.sh     # membangun antarmuka dan aplikasi, lalu membukanya
npm run live       # pekerjaan antarmuka, memuat ulang saat Anda menyimpan
```

Toolchain Rust dibekukan di `rust-toolchain.toml`. [CONTRIBUTING.md](.github/CONTRIBUTING.md) memuat apa yang dibutuhkan setiap sistem (Linux, Windows, Android) dan cara menjalankan uji.

## Berkontribusi

Laporan bug, paket untuk distribusi Anda, ide desain dan kode semua diterima. [CONTRIBUTING.md](.github/CONTRIBUTING.md) berisi setup dan peta kode, dan [Discussions](https://github.com/YashwanthKamireddi/Skykeep/discussions) tempat untuk pertanyaan dan ide. Masalah keamanan dikirim ke [laporan privat](https://github.com/YashwanthKamireddi/Skykeep/security/advisories/new).

## Lisensi

Skykeep gratis dan open source di bawah [GPL-3.0](LICENSE). Rilis Windows mengikuti [kebijakan penandatanganan kode](CODE_SIGNING_POLICY.md).

Copyright (C) 2026 Yashwanth Kamireddi. Skykeep adalah aplikasi independen, bukan dibuat atau disetujui oleh Apple Inc. Apple, iCloud, iPhone, iPad dan Mac adalah merek dagang Apple Inc., terdaftar di AS dan negara/region lain. Robot Android diambil dari karya yang dibuat dan dibagikan Google, digunakan di bawah Lisensi Atribusi Creative Commons 3.0. Tux digambar oleh Larry Ewing dengan The GIMP.