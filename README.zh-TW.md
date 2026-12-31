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

<p align="center"><a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest">下載</a> · <a href="#安裝">安裝</a> · <a href="docs/faq.md">常見問題</a> · <a href="#建置方式">建置方式</a> · <a href="#從原始碼建置">從原始碼建置</a></p>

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

- **真正的檔案夾。** iCloud 雲碟和照片會出現在檔案總管和 Linux 檔案管理器中，用 Word、Excel、Obsidian 或 KeePass 儲存，就直接存進同一個 iCloud 檔案。檔案在開啟時按需下載，也可以一鍵將整個雲碟保留在你的電腦上。
- **隨時同步。** 變更透過 Apple 自己的推播通道送達，你的編輯立即顯示，離線時的變更會在重新連線後依序傳送。
- **備份你的 iCloud。** 所有原始照片和影片，以及整個 iCloud 雲碟，複製到你選擇的檔案夾或硬碟並持續保持最新。之後可釋放 iCloud 空間：只會移除已安全備份的項目。
- **整合搜尋。** 一次搜尋所有 App 中的內容。
- **視窗關閉也會提醒。** 提醒事項和行事曆活動的通知從系統匣響起，就像手機上一樣（在 GNOME 上需搭配系統匣擴充功能）。
- **傳送到 iPhone。** 在檔案上按右鍵：照片會進入手機的「照片」App，其他檔案會進入「檔案」App。
- **可撰寫指令碼。** 提供 [`skykeep` 指令](docs/cli.md)，可用於啟動器、狀態列和指令碼，也能在同一台電腦的 Thunderbird 及其他 CalDAV App 中存取你的 iCloud 提醒事項。

## 可與你的 AI App 協同運作（依需要開啟）

向 Claude、Codex、Cursor、Gemini CLI、VS Code 或 LM Studio 詢問「這週有什麼行程？」、「把木柴加到木屋週末清單」、「把牙醫改到週五」或「找一下我關於湖邊的備忘錄」，它就能與你自己的備忘錄、提醒事項、行事曆和聯絡人協同運作。它也可以搜尋雲碟中的檔案、讀取文字檔，並依日期、名稱或相簿尋找照片；在這些地方它只看不改，也絕不會看到圖片內容。

<p align="center"><a href="docs/media/connections-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/connections-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/connections-light.webp"><img src="docs/media/connections-light.webp" width="640" alt="Skykeep 在變更前請求確認：Claude 想向 Cabin Weekend 新增 3 筆提醒事項，提供拒絕和允許按鈕"></picture></a></p>

- **加入 App 前預設關閉。** Skykeep 本身不包含任何 AI。
- **由你決定。** 為每個 App 分別選擇可見範圍；除非你明確設定免確認，Skykeep 會在每次變更前詢問你。
- **完全透明。** 「活動」頁面列出每個 App 讀取和變更過的項目，幾乎所有變更都支援還原。
- **可完全在本機私密執行。** 搭配 LM Studio 時，模型可在你自己的電腦上執行。其他 App 可能會將讀取到的內容傳送給背後的公司，而上鎖的備忘錄和已隱藏的照片絕不會被分享。

在 Windows 和 Linux 上的「設定 › 連線」中設定。它採用 MCP 協定，因此其他支援 MCP 的 App 也能連線。

## Android 版

六個 App 合而為一，支援跨所有內容搜尋、主畫面小工具，以及在手機上響起的提醒通知。你的聯絡人和行事曆也會出現在 Android 內建的 App 中。

<p align="center">
  <a href="docs/media/android/notes-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/notes-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/notes-light.webp"><img src="docs/media/android/notes-light.webp" width="260" alt="備忘錄，置頂的排在最前面"></picture></a>
  <a href="docs/media/android/calendar-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/calendar-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/calendar-light.webp"><img src="docs/media/android/calendar-light.webp" width="260" alt="行事曆：月檢視，下方是當天的活動"></picture></a>
  <a href="docs/media/android/photos-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/photos-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/photos-light.webp"><img src="docs/media/android/photos-light.webp" width="260" alt="依月份瀏覽的照片圖庫"></picture></a>
</p>

## 隱私與安全

Skykeep 只在你的裝置上執行，只與 Apple 通訊，另外僅連線到你自己加入的行事曆或聯絡人伺服器，以及用來檢查自身更新的 GitHub。沒有 Skykeep 伺服器、帳號或數據分析。登入方式與 icloud.com 完全相同，你的密碼絕不會被傳送（連 Apple 也不會收到），預設會與工作階段一同保存在系統鑰匙圈中，你也可以選擇完全不保留密碼。每個版本都由 GitHub Actions 公開建置。詳見[常見問題](docs/faq.md#is-skykeep-safe-to-use-with-my-apple-account)（英文）、[PRIVACY.md](PRIVACY.md) 和 [SECURITY.md](.github/SECURITY.md)。

## 建置方式

一個 Rust 核心引擎，上層搭配輕量的 [Tauri](https://tauri.app) 視窗。同一套程式碼涵蓋 x86 和 ARM 架構的 Windows 與 Linux，Android App 透過 UniFFI 執行同一個引擎。

- 每個畫面都直接讀取本機 SQLite 資料庫而非網路，無論是否連線都能瞬間開啟。
- 來自 iPhone 的變更透過 Apple 自己的推播通道送達，不需輪詢，引擎閒置時 CPU 使用率低於單核心 0.1%。
- 你的編輯立即顯示並透過寄件匣送出：依序傳送、離線時暫存、重複傳送也安全。
- 備忘錄採用 Apple 自己的 CRDT 合併，在兩台裝置上同時輸入也能保留雙方的編輯。
- 每次發布前都會執行 2,000+ 項 Rust 測試，並在 Ubuntu、Debian、Mint、Fedora、openSUSE、Arch 和 Windows 上實際安裝與啟動驗證。

| Crate | 職責 |
|---|---|
| [`quince-core`](crates/quince-core) | 本機資料庫：SQLite、資料庫遷移以及所有變更必經的寄件匣 |
| [`quince-icloud`](crates/quince-icloud) | Apple 的 Web 服務介面，每項服務對應一個模組 |
| [`quince-sync`](crates/quince-sync) | 將 iCloud 資料讀取到資料庫並傳送寄件匣中的變更 |
| [`quince-auth`](crates/quince-auth) | 登入（SRP）、雙重認證驗證碼、安全密鑰和工作階段管理 |
| [`quince-vfs`](crates/quince-vfs) | 將 iCloud 雲碟和照片掛載為檔案夾：Linux 上使用 FUSE，Windows 上使用 Cloud Files |
| [`quince-connect`](crates/quince-connect) | 連線功能：供 AI App 使用的 MCP 伺服器，具存取權限層級與核准機制 |
| [`quince-mobile`](crates/quince-mobile) | 供 Android 使用的引擎介面，透過 UniFFI 提供 |
| [`src-tauri`](src-tauri)、[`src`](src) | 桌面版 App 與其 React 介面 |

完整架構說明請見 [ARCHITECTURE.md](ARCHITECTURE.md)。

## 安裝

### Windows

Windows 10（2004 或更新版本）和 Windows 11，支援 x64 和 ARM。

- **[Microsoft Store](https://apps.microsoft.com/detail/9P6B042JNK54)**（建議）：由 Microsoft 簽署，並透過 Store 自動更新。
- **安裝程式：** [x64](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-x64-setup.exe) · [ARM64](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-arm64-setup.exe) · [MSI](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-x64.msi)（用於集中部署）。安裝程式會讓 Skykeep 保持最新。此安裝程式尚未簽署，首次執行時 Windows 會先顯示警告：請選擇**其他資訊**，再點選**仍要執行**。Microsoft Store 版本沒有此警告。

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
| `.deb`（Ubuntu 24.04、Debian 13、Mint 22 或更新版本） | [下載](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-amd64.deb) | [下載](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-arm64.deb) | `sudo apt install ./Skykeep-linux-amd64.deb` |
| `.rpm`（Fedora、openSUSE） | [下載](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-x86_64.rpm) | [下載](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-aarch64.rpm) | `sudo dnf install ./Skykeep-linux-x86_64.rpm` |
| AppImage（其他發行版，Ubuntu 22.04 或更新版本） | [下載](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-x86_64.AppImage) | | `chmod +x Skykeep-linux-x86_64.AppImage && ./Skykeep-linux-x86_64.AppImage` |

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

## 從原始碼建置

```sh
git clone https://github.com/YashwanthKamireddi/Skykeep.git && cd Skykeep
npm ci
scripts/run.sh     # 建置介面與 App 並開啟
npm run live       # 介面開發模式，儲存即自動重新載入
```

Rust 工具鏈版本固定在 `rust-toolchain.toml` 中。[CONTRIBUTING.md](.github/CONTRIBUTING.md) 列出各系統（Linux、Windows、Android）的需求以及執行測試的方式。

## 參與貢獻

歡迎提交問題回報、為你的發行版打包、設計想法與程式碼。[CONTRIBUTING.md](.github/CONTRIBUTING.md) 包含環境設定和程式碼導覽，提問和討論請至 [Discussions](https://github.com/YashwanthKamireddi/Skykeep/discussions)。安全問題請透過[私密回報](https://github.com/YashwanthKamireddi/Skykeep/security/advisories/new)提交。

## 授權

Skykeep 是採用 [GPL-3.0](LICENSE) 授權的自由開源軟體。Windows 版本遵循[程式碼簽署政策](CODE_SIGNING_POLICY.md)。

Copyright (C) 2026 Yashwanth Kamireddi. Skykeep 是獨立 App，並非由 Apple Inc. 製作或認可。Apple、iCloud、iPhone、iPad 和 Mac 是 Apple Inc. 在美國及其他國家和地區註冊的商標。Android 機器人圖案複製自 Google 建立和分享的作品，依據創用 CC 3.0 姓名標示授權條款使用。Tux 由 Larry Ewing 使用 The GIMP 繪製。
