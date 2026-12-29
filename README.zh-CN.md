<p align="center">
  <img src="docs/media/icons/logo.png" alt="Skykeep 图标" width="96" height="96">
</p>

<h1 align="center">Skykeep</h1>

<p align="center"><strong>你 iPhone 上的 iCloud，现在也在 Windows、Linux 和 Android 上。</strong><br>备忘录、提醒事项、日历、通讯录、iCloud 云盘和照片，都是原生应用，数据保存在你的设备上，并与 iPhone、iPad 和 Mac 双向同步。</p>

<p align="center"><a href="README.md">English</a> · <a href="README.es.md">Español</a> · <a href="README.de.md">Deutsch</a> · <a href="README.id.md">Bahasa Indonesia</a> · <strong>简体中文</strong> · <a href="README.zh-TW.md">繁體中文</a></p>

<p align="center">
  <a href="ARCHITECTURE.md"><img src="https://img.shields.io/badge/built_with-Rust-2f9bff?style=flat-square&labelColor=1c1c1e&color=2f9bff&logo=rust&logoColor=white" alt="使用 Rust 构建"></a>
  <a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest"><img src="https://img.shields.io/github/v/release/YashwanthKamireddi/Skykeep?style=flat-square&labelColor=1c1c1e&color=2f9bff&label=release" alt="最新版本"></a>
  <a href="https://github.com/YashwanthKamireddi/Skykeep/releases"><img src="https://img.shields.io/github/downloads/YashwanthKamireddi/Skykeep/total?style=flat-square&labelColor=1c1c1e&color=2f9bff&label=downloads" alt="下载量"></a>
  <a href="#安装"><img src="https://img.shields.io/badge/platforms-Windows%20%C2%B7%20Linux%20%C2%B7%20Android-2f9bff?style=flat-square&labelColor=1c1c1e" alt="Windows、Linux 和 Android"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2f9bff?style=flat-square&labelColor=1c1c1e" alt="GPL-3.0 许可证"></a>
</p>

<p align="center"><a href="https://apps.microsoft.com/detail/9P6B042JNK54"><img src="docs/media/badges/windows.svg" alt="下载 Windows 版（Microsoft Store）" height="52"></a>&nbsp;<a href="#linux"><img src="docs/media/badges/linux.svg" alt="下载 Linux 版" height="52"></a>&nbsp;<a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-android.apk"><img src="docs/media/badges/android.svg" alt="下载 Android 版" height="52"></a></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/hero-anim-dark.webp">
    <source media="(prefers-color-scheme: light)" srcset="docs/media/hero-anim-light.webp">
    <img src="docs/media/hero-anim-light.webp" width="838" alt="Skykeep 的概览页和六个应用；备忘录、提醒事项、日历、通讯录、云盘和照片各自从卡片打开，拥有独立窗口">
  </picture>
</p>

## 六个应用，一个资料库

每个应用都有自己的窗口和启动图标，读取的是你电脑上的资料库，所以打开即用，离线也能工作。

<table>
<tr>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/notes.png" width="24" height="24" alt="">&nbsp;备忘录</h3>
文件夹、标签、核对清单、表格、图片，以及加锁的备忘录。

<a href="docs/media/notes-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/notes-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/notes-light.webp"><img src="docs/media/notes-light.webp" width="410" alt="备忘录：文件夹、置顶备忘录，以及一条带有标签、链接、图片、核对清单和表格的备忘录"></picture></a>
</td>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/reminders.png" width="24" height="24" alt="">&nbsp;提醒事项</h3>
列表、分组、子任务、旗标、标签和智能列表。

<a href="docs/media/reminders-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/reminders-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/reminders-light.webp"><img src="docs/media/reminders-light.webp" width="410" alt="提醒事项：一个带有分组、子任务、旗标和标签的列表，旁边是智能列表"></picture></a>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/calendar.png" width="24" height="24" alt="">&nbsp;日历</h3>
日、周、月、年视图，显示提醒事项，支持 CalDAV 账户。

<a href="docs/media/calendar-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/calendar-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/calendar-light.webp"><img src="docs/media/calendar-light.webp" width="410" alt="日历：一周视图，包含四个日历、一次全天出行、一个生日和提醒事项"></picture></a>
</td>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/contacts.png" width="24" height="24" alt="">&nbsp;通讯录</h3>
所有字段、分组、照片和关联人。

<a href="docs/media/contacts-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/contacts-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/contacts-light.webp"><img src="docs/media/contacts-light.webp" width="410" alt="通讯录：一张完整的名片，包含照片、分组和关联人"></picture></a>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/drive.png" width="24" height="24" alt="">&nbsp;iCloud 云盘</h3>
缩略图预览，并在电脑上成为一个真正的文件夹。

<a href="docs/media/drive-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/drive-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/drive-light.webp"><img src="docs/media/drive-light.webp" width="410" alt="iCloud 云盘：网格视图中的文件夹，显示图片和文稿缩略图"></picture></a>
</td>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/photos.png" width="24" height="24" alt="">&nbsp;照片</h3>
完整的图库，每张照片都是原始尺寸。

<a href="docs/media/photos-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/photos-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/photos-light.webp"><img src="docs/media/photos-light.webp" width="410" alt="照片：按月份浏览的图库，包含视频、个人收藏和相簿"></picture></a>
</td>
</tr>
</table>

## 更多功能

- **真正的文件夹。** iCloud 云盘和照片会出现在文件资源管理器和 Linux 文件管理器中，用 Word、Excel、Obsidian 或 KeePass 保存，就直接存进同一个 iCloud 文件。
- **始终同步。** 更改通过 Apple 自己的推送通道送达，你的编辑立即显示，离线时的更改会在重新联网后按顺序发送。
- **窗口关闭也有提醒。** 提醒事项和日历事件的提醒从系统托盘响起，就像手机上一样。
- **统一搜索。** 一次搜索所有应用中的内容。
- **备份 iCloud。** 所有原始照片和视频，以及整个 iCloud 云盘，复制到你选择的文件夹或硬盘，并保持最新。
- **发送到 iPhone。** 右键点击任何文件，即可发送到你的手机。
- **连接。** 支持 MCP 的 AI 应用（例如 Claude）可以读取和修改你的备忘录、提醒事项和日历，共享任何内容前都需要你批准。
- **可脚本化。** 提供 [`skykeep` 命令](docs/cli.md)，可用于启动器、状态栏和脚本。

## Android 版

备忘录、提醒事项、日历、照片和 iCloud 云盘都是独立应用，你的通讯录和日历也会出现在 Android 自带的通讯录和日历中。

<p align="center">
  <a href="docs/media/android/notes-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/notes-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/notes-light.webp"><img src="docs/media/android/notes-light.webp" width="260" alt="备忘录，置顶的排在最前"></picture></a>
  <a href="docs/media/android/calendar-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/calendar-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/calendar-light.webp"><img src="docs/media/android/calendar-light.webp" width="260" alt="日历：月视图，下方是当天的事件"></picture></a>
  <a href="docs/media/android/photos-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/photos-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/photos-light.webp"><img src="docs/media/android/photos-light.webp" width="260" alt="按月份浏览的照片图库"></picture></a>
</p>

## 隐私与安全

Skykeep 只在你的设备上运行，只与 Apple 通信，另外仅连接你自己添加的日历或通讯录服务器，以及用于检查自身更新的 GitHub。没有 Skykeep 服务器、账户或数据分析。登录方式与 icloud.com 完全相同，会话保存在系统钥匙串中，每个版本都由 GitHub Actions 公开构建。详见[常见问题](docs/faq.md#is-skykeep-safe-to-use-with-my-apple-account)（英文）、[PRIVACY.md](PRIVACY.md) 和 [SECURITY.md](.github/SECURITY.md)。

## 安装

### Windows

Windows 10（2004 或更高版本）和 Windows 11，支持 x64 和 ARM。

- **[Microsoft Store](https://apps.microsoft.com/detail/9P6B042JNK54)**（推荐）：由 Microsoft 签名，并通过 Store 自动更新。
- **安装程序：** [x64](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-x64-setup.exe) · [ARM64](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-arm64-setup.exe) · [MSI](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-x64.msi)（用于集中部署）。安装程序会让 Skykeep 保持最新。

### Linux

通过软件商店安装，会自动更新：

| 商店 | 命令 |
|---|---|
| [Snap Store](https://snapcraft.io/skykeep) | `sudo snap install skykeep && sudo snap connect skykeep:password-manager-service` |
| Fedora 和 Fedora Asahi（COPR） | `sudo dnf copr enable yashonfed/skykeep && sudo dnf install skykeep` |
| Arch（AUR） | `yay -S skykeep` |

或者从[最新版本](https://github.com/YashwanthKamireddi/Skykeep/releases/latest)下载安装包：

| 格式 | x86_64 | ARM64 | 安装 |
|---|---|---|---|
| `.deb`（Ubuntu、Debian、Mint） | [下载](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-amd64.deb) | [下载](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-arm64.deb) | `sudo apt install ./Skykeep-linux-amd64.deb` |
| `.rpm`（Fedora、openSUSE） | [下载](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-x86_64.rpm) | [下载](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-aarch64.rpm) | `sudo dnf install ./Skykeep-linux-x86_64.rpm` |
| AppImage（任何发行版） | [下载](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-x86_64.AppImage) | | `chmod +x Skykeep-linux-x86_64.AppImage && ./Skykeep-linux-x86_64.AppImage` |

AppImage 会自动更新。`.deb` 或 `.rpm` 会在有新版本时提醒你，下载新版覆盖安装即可。

<details>
<summary>Ubuntu、Fedora、openSUSE 和 Arch 说明</summary>

- **Snap：** 第二条命令让 Skykeep 通过系统钥匙串保持登录。
- **Ubuntu 上的 AppImage：** 需要先安装一次 `libfuse2t64`（22.04 上为 `libfuse2`）。
- **Fedora 和 openSUSE 上的 iPhone 照片（HEIC）：** 这两个发行版出于专利原因不带解码器。Fedora 上启用 RPM Fusion 后运行 `sudo dnf install libheif-freeworld`；openSUSE 上添加 Packman 后安装 `libheif1`。
- **openSUSE Tumbleweed：** `sudo zypper install --allow-unsigned-rpm ./Skykeep-linux-x86_64.rpm`
- **Arch：** 如需将云盘和照片作为文件夹使用，还要运行 `sudo pacman -S fuse3`。
</details>

### Android

Android 10 或更高版本，64 位 ARM。使用 [Obtainium](https://apps.obtainium.imranr.dev/redirect?r=obtainium://add/https://github.com/YashwanthKamireddi/Skykeep) 安装可自动更新，也可以直接下载 [APK](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-android.apk)。

### 登录

使用你的 Apple 账户登录，并在 iPhone、iPad 或 Mac 上批准，与登录 icloud.com 相同。开启了“高级数据保护”？请先打开**在网页上访问 iCloud 数据**（iPhone：设置 › 你的名字 › iCloud）。

## 开发者

Skykeep 由 Rust 引擎和轻量的 [Tauri](https://tauri.app) 窗口组成，同一套代码覆盖 x86 和 ARM 上的 Windows 与 Linux，Android 应用通过 UniFFI 运行同一个引擎。架构、构建方法和贡献指南请见[英文 README](README.md#how-its-built)、[ARCHITECTURE.md](ARCHITECTURE.md) 和 [CONTRIBUTING.md](.github/CONTRIBUTING.md)。欢迎提交问题报告、发行版打包、设计建议和代码；提问和想法请到 [Discussions](https://github.com/YashwanthKamireddi/Skykeep/discussions)，安全问题请通过[私密报告](https://github.com/YashwanthKamireddi/Skykeep/security/advisories/new)提交。

## 许可证

Skykeep 是基于 [GPL-3.0](LICENSE) 的自由开源软件。Windows 版本遵循[代码签名政策](CODE_SIGNING_POLICY.md)。

Copyright (C) 2026 Yashwanth Kamireddi. Skykeep 是独立应用，并非由 Apple Inc. 制作或认可。Apple、iCloud、iPhone、iPad 和 Mac 是 Apple Inc. 在美国和其他国家和地区注册的商标。Android 机器人图案复制自 Google 创建和分享的作品，依据知识共享 3.0 署名许可使用。Tux 由 Larry Ewing 使用 The GIMP 绘制。
