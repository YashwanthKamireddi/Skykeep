<p align="center">
  <img src="docs/media/icons/logo.png" alt="Skykeep 圖示" width="96" height="96">
</p>

<h1 align="center">Skykeep</h1>

<p align="center"><strong>你 iPhone 上的 iCloud，現在也在 Windows、Linux 和 Android 上。</strong><br>備忘錄、提醒事項、行事曆、聯絡人、iCloud 雲碟和照片，都是原生 App，資料保存在你的裝置上，並與 iPhone、iPad 和 Mac 雙向同步。</p>

<p align="center"><a href="README.md">English</a> · <a href="README.es.md">Español</a> · <a href="README.de.md">Deutsch</a> · <a href="README.id.md">Bahasa Indonesia</a> · <a href="README.zh-CN.md">简体中文</a> · <strong>繁體中文</strong></p>

<p align="center">
  <a href="ARCHITECTURE.md"><img src="https://img.shields.io/badge/built_with-Rust-2f9bff?style=flat-square&labelColor=1c1c1e&color=2f9bff&logo=rust&logoColor=white" alt="以 Rust 打造"></a>
  <a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest"><img src="https://img.shields.io/github/v/release/YashwanthKamireddi/Skykeep?style=flat-square&labelColor=1c1c1e&color=2f9bff&label=release" alt="最新版本"></a>
  <a href="https://github.com/YashwanthKamireddi/Skykeep/releases"><img src="https://img.shields.io/github/downloads/YashwanthKamireddi/Skykeep/total?style=flat-square&labelColor=1c1c1e&color=2f9bff&label=downloads" alt="下載次數"></a>
  <a href="#安裝"><img src="https://img.shields.io/badge/platforms-Windows%20%C2%B7%20Linux%20%C2%B7%20Android-2f9bff?style=flat-square&labelColor=1c1c1e" alt="Windows、Linux 和 Android"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2f9bff?style=flat-square&labelColor=1c1c1e" alt="GPL-3.0 授權"></a>
</p>

<p align="center"><a href="https://apps.microsoft.com/detail/9P6B042JNK54"><img src="docs/media/badges/windows.svg" alt="下載 Windows 版（Microsoft Store）" height="52"></a>&nbsp;<a href="#linux"><img src="docs/media/badges/linux.svg" alt="下載 Linux 版" height="52"></a>&nbsp;<a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-android.apk"><img src="docs/media/badges/android.svg" alt="下載 Android 版" height="52"></a></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/hero-anim-dark.webp">
    <source media="(prefers-color-scheme: light)" srcset="docs/media/hero-anim-light.webp">
    <img src="docs/media/hero-anim-light.webp" width="838" alt="Skykeep 的首頁和六個 App；備忘錄、提醒事項、行事曆、聯絡人、雲碟和照片各自從卡片開啟，擁有獨立視窗">
  </picture>
</p>

## 六個 App，一個資料庫

每個 App 都有自己的視窗和啟動圖示，讀取的是你電腦上的資料庫，所以一打開就能用，離線也能運作。

<table>
<tr>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/notes.png" width="24" height="24" alt="">&nbsp;備忘錄</h3>
檔案夾、標籤、核對清單、表格、圖片，以及上鎖的備忘錄。

<a href="docs/media/notes-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/notes-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/notes-light.webp"><img src="docs/media/notes-light.webp" width="410" alt="備忘錄：檔案夾、置頂備忘錄，以及一則包含標籤、連結、圖片、核對清單和表格的備忘錄"></picture></a>
</td>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/reminders.png" width="24" height="24" alt="">&nbsp;提醒事項</h3>
列表、區塊、子任務、旗標、標籤和智慧型列表。

<a href="docs/media/reminders-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/reminders-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/reminders-light.webp"><img src="docs/media/reminders-light.webp" width="410" alt="提醒事項：一個包含區塊、子任務、旗標和標籤的列表，旁邊是智慧型列表"></picture></a>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/calendar.png" width="24" height="24" alt="">&nbsp;行事曆</h3>
日、週、月、年檢視，顯示提醒事項，支援 CalDAV 帳號。

<a href="docs/media/calendar-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/calendar-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/calendar-light.webp"><img src="docs/media/calendar-light.webp" width="410" alt="行事曆：一週檢視，包含四個行事曆、一趟整天的旅程、一個生日和提醒事項"></picture></a>
</td>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/contacts.png" width="24" height="24" alt="">&nbsp;聯絡人</h3>
所有欄位、群組、照片和相關人員。

<a href="docs/media/contacts-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/contacts-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/contacts-light.webp"><img src="docs/media/contacts-light.webp" width="410" alt="聯絡人：一張完整的名片，包含照片、群組和相關人員"></picture></a>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/drive.png" width="24" height="24" alt="">&nbsp;iCloud 雲碟</h3>
縮圖預覽，並在電腦上成為真正的檔案夾。

<a href="docs/media/drive-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/drive-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/drive-light.webp"><img src="docs/media/drive-light.webp" width="410" alt="iCloud 雲碟：格狀檢視中的檔案夾，顯示圖片和文件縮圖"></picture></a>
</td>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/photos.png" width="24" height="24" alt="">&nbsp;照片</h3>
完整的圖庫，每張照片都是原始尺寸。

<a href="docs/media/photos-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/photos-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/photos-light.webp"><img src="docs/media/photos-light.webp" width="410" alt="照片：依月份瀏覽的圖庫，包含影片、喜好項目和相簿"></picture></a>
</td>
</tr>
</table>

## 更多功能

- **真正的檔案夾。** iCloud 雲碟和照片會出現在檔案總管和 Linux 檔案管理器中，用 Word、Excel、Obsidian 或 KeePass 儲存，就直接存進同一個 iCloud 檔案。
- **隨時同步。** 變更透過 Apple 自己的推播通道送達，你的編輯立即顯示，離線時的變更會在重新連線後依序傳送。
- **視窗關閉也會提醒。** 提醒事項和行事曆活動的通知從系統匣響起，就像手機上一樣。
- **整合搜尋。** 一次搜尋所有 App 中的內容。
- **備份 iCloud。** 所有原始照片和影片，以及整個 iCloud 雲碟，複製到你選擇的檔案夾或硬碟，並持續保持最新。
- **傳送到 iPhone。** 在任何檔案上按右鍵，即可傳送到你的手機。
- **連線。** 支援 MCP 的 AI App（例如 Claude）可以讀取和修改你的備忘錄、提醒事項和行事曆，分享任何內容前都需要你核准。
- **可撰寫指令碼。** 提供 [`skykeep` 指令](docs/cli.md)，可用於啟動器、狀態列和指令碼。

## Android 版

備忘錄、提醒事項、行事曆、照片和 iCloud 雲碟都是獨立 App，你的聯絡人和行事曆也會出現在 Android 內建的聯絡人和日曆中。

<p align="center">
  <a href="docs/media/android/notes-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/notes-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/notes-light.webp"><img src="docs/media/android/notes-light.webp" width="260" alt="備忘錄，置頂的排在最前面"></picture></a>
  <a href="docs/media/android/calendar-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/calendar-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/calendar-light.webp"><img src="docs/media/android/calendar-light.webp" width="260" alt="行事曆：月檢視，下方是當天的活動"></picture></a>
  <a href="docs/media/android/photos-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/photos-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/photos-light.webp"><img src="docs/media/android/photos-light.webp" width="260" alt="依月份瀏覽的照片圖庫"></picture></a>
</p>

## 隱私與安全

Skykeep 只在你的裝置上執行，只與 Apple 通訊，另外僅連線到你自己加入的行事曆或聯絡人伺服器，以及用來檢查自身更新的 GitHub。沒有 Skykeep 伺服器、帳號或數據分析。登入方式與 icloud.com 完全相同，工作階段保存在系統鑰匙圈中，每個版本都由 GitHub Actions 公開建置。詳見[常見問題](docs/faq.md#is-skykeep-safe-to-use-with-my-apple-account)（英文）、[PRIVACY.md](PRIVACY.md) 和 [SECURITY.md](.github/SECURITY.md)。

## 安裝

### Windows

Windows 10（2004 或更新版本）和 Windows 11，支援 x64 和 ARM。

- **[Microsoft Store](https://apps.microsoft.com/detail/9P6B042JNK54)**（建議）：由 Microsoft 簽署，並透過 Store 自動更新。
- **安裝程式：** [x64](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-x64-setup.exe) · [ARM64](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-arm64-setup.exe) · [MSI](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-x64.msi)（用於集中部署）。安裝程式會讓 Skykeep 保持最新。

### Linux

透過軟體商店安裝，會自動更新：

| 商店 | 指令 |
|---|---|
| [Snap Store](https://snapcraft.io/skykeep) | `sudo snap install skykeep && sudo snap connect skykeep:password-manager-service` |
| Fedora 和 Fedora Asahi（COPR） | `sudo dnf copr enable yashonfed/skykeep && sudo dnf install skykeep` |
| Arch（AUR） | `yay -S skykeep` |

或從[最新版本](https://github.com/YashwanthKamireddi/Skykeep/releases/latest)下載安裝套件：

| 格式 | x86_64 | ARM64 | 安裝 |
|---|---|---|---|
| `.deb`（Ubuntu、Debian、Mint） | [下載](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-amd64.deb) | [下載](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-arm64.deb) | `sudo apt install ./Skykeep-linux-amd64.deb` |
| `.rpm`（Fedora、openSUSE） | [下載](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-x86_64.rpm) | [下載](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-aarch64.rpm) | `sudo dnf install ./Skykeep-linux-x86_64.rpm` |
| AppImage（任何發行版） | [下載](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-x86_64.AppImage) | | `chmod +x Skykeep-linux-x86_64.AppImage && ./Skykeep-linux-x86_64.AppImage` |

AppImage 會自動更新。`.deb` 或 `.rpm` 會在有新版本時通知你，下載新版覆蓋安裝即可。

<details>
<summary>Ubuntu、Fedora、openSUSE 和 Arch 說明</summary>

- **Snap：** 第二條指令讓 Skykeep 透過系統鑰匙圈保持登入。
- **Ubuntu 上的 AppImage：** 需要先安裝一次 `libfuse2t64`（22.04 上為 `libfuse2`）。
- **Fedora 和 openSUSE 上的 iPhone 照片（HEIC）：** 這兩個發行版因專利原因不附解碼器。Fedora 上啟用 RPM Fusion 後執行 `sudo dnf install libheif-freeworld`；openSUSE 上加入 Packman 後安裝 `libheif1`。
- **openSUSE Tumbleweed：** `sudo zypper install --allow-unsigned-rpm ./Skykeep-linux-x86_64.rpm`
- **Arch：** 若要將雲碟和照片作為檔案夾使用，還需執行 `sudo pacman -S fuse3`。
</details>

### Android

Android 10 或更新版本，64 位元 ARM。使用 [Obtainium](https://apps.obtainium.imranr.dev/redirect?r=obtainium://add/https://github.com/YashwanthKamireddi/Skykeep) 安裝可自動更新，也可以直接下載 [APK](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-android.apk)。

### 登入

使用你的 Apple 帳號登入，並在 iPhone、iPad 或 Mac 上核准，與登入 icloud.com 相同。開啟了「進階資料保護」？請先開啟**在網頁上取用 iCloud 資料**（iPhone：設定 › 你的名字 › iCloud）。

## 開發者

Skykeep 由 Rust 引擎和輕量的 [Tauri](https://tauri.app) 視窗組成，同一套程式碼涵蓋 x86 和 ARM 上的 Windows 與 Linux，Android App 透過 UniFFI 執行同一個引擎。架構、建置方式和貢獻指南請見[英文 README](README.md#how-its-built)、[ARCHITECTURE.md](ARCHITECTURE.md) 和 [CONTRIBUTING.md](.github/CONTRIBUTING.md)。歡迎提交問題回報、發行版打包、設計建議和程式碼；提問和想法請到 [Discussions](https://github.com/YashwanthKamireddi/Skykeep/discussions)，安全問題請透過[私密回報](https://github.com/YashwanthKamireddi/Skykeep/security/advisories/new)提交。

## 授權

Skykeep 是採用 [GPL-3.0](LICENSE) 授權的自由開源軟體。Windows 版本遵循[程式碼簽署政策](CODE_SIGNING_POLICY.md)。

Copyright (C) 2026 Yashwanth Kamireddi. Skykeep 是獨立 App，並非由 Apple Inc. 製作或認可。Apple、iCloud、iPhone、iPad 和 Mac 是 Apple Inc. 在美國及其他國家和地區註冊的商標。Android 機器人圖案複製自 Google 建立和分享的作品，依據創用 CC 3.0 姓名標示授權條款使用。Tux 由 Larry Ewing 使用 The GIMP 繪製。
