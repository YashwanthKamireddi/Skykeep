<p align="center">
  <img src="docs/media/icons/logo.png" alt="Logotipo de Skykeep" width="96" height="96">
</p>

<h1 align="center">Skykeep</h1>

<p align="center"><strong>El iCloud de tu iPhone, en Windows, Linux y Android.</strong><br>Notas, Recordatorios, Calendario, Contactos, iCloud Drive y Fotos como apps nativas, guardadas en tu dispositivo y sincronizadas en ambos sentidos con tu iPhone, iPad y Mac.</p>

<p align="center"><a href="README.md">English</a> · <strong>Español</strong> · <a href="README.de.md">Deutsch</a> · <a href="README.id.md">Bahasa Indonesia</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a></p>

<p align="center">
  <a href="ARCHITECTURE.md"><img src="https://img.shields.io/badge/built_with-Rust-2f9bff?style=flat-square&labelColor=1c1c1e&color=2f9bff&logo=rust&logoColor=white" alt="Hecho con Rust"></a>
  <a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest"><img src="https://img.shields.io/github/v/release/YashwanthKamireddi/Skykeep?style=flat-square&labelColor=1c1c1e&color=2f9bff&label=release" alt="Última versión"></a>
  <a href="https://github.com/YashwanthKamireddi/Skykeep/releases"><img src="https://img.shields.io/github/downloads/YashwanthKamireddi/Skykeep/total?style=flat-square&labelColor=1c1c1e&color=2f9bff&label=downloads" alt="Descargas"></a>
  <a href="#instalación"><img src="https://img.shields.io/badge/platforms-Windows%20%C2%B7%20Linux%20%C2%B7%20Android-2f9bff?style=flat-square&labelColor=1c1c1e" alt="Windows, Linux y Android"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2f9bff?style=flat-square&labelColor=1c1c1e" alt="Licencia GPL-3.0"></a>
</p>

<p align="center"><a href="https://apps.microsoft.com/detail/9P6B042JNK54"><img src="docs/media/badges/windows.svg" alt="Descargar para Windows (Microsoft Store)" height="52"></a>&nbsp;<a href="#linux"><img src="docs/media/badges/linux.svg" alt="Descargar para Linux" height="52"></a>&nbsp;<a href="https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-android.apk"><img src="docs/media/badges/android.svg" alt="Descargar para Android" height="52"></a></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/hero-anim-dark.webp">
    <source media="(prefers-color-scheme: light)" srcset="docs/media/hero-anim-light.webp">
    <img src="docs/media/hero-anim-light.webp" width="838" alt="El Inicio de Skykeep con sus seis apps; Notas, Recordatorios, Calendario, Contactos, Drive y Fotos se abren desde su tarjeta, cada una en su propia ventana">
  </picture>
</p>

## Seis apps, una biblioteca

Cada app tiene su propia ventana e icono, y lee una biblioteca guardada en tu ordenador, así que se abre al instante y funciona sin conexión.

<table>
<tr>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/notes.png" width="24" height="24" alt="">&nbsp;Notas</h3>
Carpetas, etiquetas, listas de comprobación, tablas, imágenes y notas bloqueadas.

<a href="docs/media/notes-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/notes-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/notes-light.webp"><img src="docs/media/notes-light.webp" width="410" alt="Notas: carpetas, notas fijadas y una nota con una etiqueta, un enlace, una imagen, una lista de comprobación y una tabla"></picture></a>
</td>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/reminders.png" width="24" height="24" alt="">&nbsp;Recordatorios</h3>
Listas, secciones, subtareas, indicadores, etiquetas y listas inteligentes.

<a href="docs/media/reminders-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/reminders-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/reminders-light.webp"><img src="docs/media/reminders-light.webp" width="410" alt="Recordatorios: una lista con secciones, subtareas, indicadores y etiquetas, con las listas inteligentes al lado"></picture></a>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/calendar.png" width="24" height="24" alt="">&nbsp;Calendario</h3>
Del día al año, con recordatorios y cuentas CalDAV.

<a href="docs/media/calendar-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/calendar-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/calendar-light.webp"><img src="docs/media/calendar-light.webp" width="410" alt="Calendario: una semana con cuatro calendarios, un viaje de todo el día, un cumpleaños y recordatorios"></picture></a>
</td>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/contacts.png" width="24" height="24" alt="">&nbsp;Contactos</h3>
Todos los campos, listas, fotos y nombres relacionados.

<a href="docs/media/contacts-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/contacts-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/contacts-light.webp"><img src="docs/media/contacts-light.webp" width="410" alt="Contactos: una ficha completa con fotos, listas y nombres relacionados"></picture></a>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/drive.png" width="24" height="24" alt="">&nbsp;iCloud Drive</h3>
Miniaturas, y una carpeta real en tu ordenador.

<a href="docs/media/drive-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/drive-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/drive-light.webp"><img src="docs/media/drive-light.webp" width="410" alt="iCloud Drive: una carpeta en vista de cuadrícula con miniaturas de imágenes y documentos"></picture></a>
</td>
<td width="50%" valign="top">
<h3><img src="docs/media/icons/photos.png" width="24" height="24" alt="">&nbsp;Fotos</h3>
Toda la fototeca, cada foto a tamaño completo.

<a href="docs/media/photos-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/photos-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/photos-light.webp"><img src="docs/media/photos-light.webp" width="410" alt="Fotos: la fototeca por meses, con vídeos, favoritas y álbumes"></picture></a>
</td>
</tr>
</table>

## Y además

- **Carpetas reales.** iCloud Drive y Fotos aparecen en el Explorador de archivos y en los gestores de archivos de Linux, y lo que guardes desde Word, Excel, Obsidian o KeePass va al mismo archivo de iCloud.
- **Siempre sincronizado.** Los cambios llegan por el propio canal push de Apple, tus ediciones se ven al instante y se envían en orden cuando vuelves a tener conexión.
- **Avisos sin ninguna ventana abierta.** Los avisos de recordatorios y eventos suenan desde la bandeja del sistema, como en tu teléfono.
- **Una sola búsqueda.** Encuentra cualquier cosa en todas las apps a la vez.
- **Copia de seguridad de iCloud.** Todas las fotos y vídeos originales, y todo iCloud Drive, copiados a la carpeta o el disco que elijas y siempre al día.
- **Enviar al iPhone.** Haz clic derecho en cualquier archivo y envíalo a tu teléfono.
- **Conexiones.** Las apps de IA compatibles con MCP, como Claude, pueden leer y cambiar tus Notas, Recordatorios y Calendario, con tu aprobación para todo lo que compartan.
- **Programable.** Un [comando `skykeep`](docs/cli.md) para lanzadores, barras de estado y scripts.

## En Android

Notas, Recordatorios, Calendario, Fotos e iCloud Drive como apps, y tus contactos y calendarios también en los Contactos y el Calendario propios de Android.

<p align="center">
  <a href="docs/media/android/notes-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/notes-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/notes-light.webp"><img src="docs/media/android/notes-light.webp" width="260" alt="Notas, con las fijadas primero"></picture></a>
  <a href="docs/media/android/calendar-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/calendar-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/calendar-light.webp"><img src="docs/media/android/calendar-light.webp" width="260" alt="Calendario: el mes, con los eventos del día debajo"></picture></a>
  <a href="docs/media/android/photos-light.webp"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/media/android/photos-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/media/android/photos-light.webp"><img src="docs/media/android/photos-light.webp" width="260" alt="La fototeca por meses"></picture></a>
</p>

## Privacidad y seguridad

Skykeep solo se ejecuta en tus dispositivos y solo habla con Apple, además de los servidores de calendario o contactos que tú añadas y GitHub para sus propias actualizaciones. No hay servidores, cuentas ni analíticas de Skykeep. Inicias sesión exactamente como en icloud.com, tu sesión se guarda en el llavero del sistema y cada versión se compila públicamente en GitHub Actions. Más información en las [preguntas frecuentes](docs/faq.md#is-skykeep-safe-to-use-with-my-apple-account) (en inglés), [PRIVACY.md](PRIVACY.md) y [SECURITY.md](.github/SECURITY.md).

## Instalación

### Windows

Windows 10 (versión 2004 o posterior) y Windows 11, en x64 y ARM.

- **[Microsoft Store](https://apps.microsoft.com/detail/9P6B042JNK54)** (recomendado): firmada por Microsoft y actualizada por la Store.
- **Instalador:** [x64](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-x64-setup.exe) · [ARM64](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-arm64-setup.exe) · [MSI](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-windows-x64.msi) para instalaciones gestionadas. El instalador mantiene Skykeep al día.

### Linux

Desde una tienda, que mantiene Skykeep al día:

| Tienda | Comando |
|---|---|
| [Snap Store](https://snapcraft.io/skykeep) | `sudo snap install skykeep && sudo snap connect skykeep:password-manager-service` |
| Fedora y Fedora Asahi (COPR) | `sudo dnf copr enable yashonfed/skykeep && sudo dnf install skykeep` |
| Arch (AUR) | `yay -S skykeep` |

O un paquete de la [última versión](https://github.com/YashwanthKamireddi/Skykeep/releases/latest):

| Formato | x86_64 | ARM64 | Instalación |
|---|---|---|---|
| `.deb` (Ubuntu, Debian, Mint) | [descargar](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-amd64.deb) | [descargar](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-arm64.deb) | `sudo apt install ./Skykeep-linux-amd64.deb` |
| `.rpm` (Fedora, openSUSE) | [descargar](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-x86_64.rpm) | [descargar](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-aarch64.rpm) | `sudo dnf install ./Skykeep-linux-x86_64.rpm` |
| AppImage (cualquier distribución) | [descargar](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-linux-x86_64.AppImage) | | `chmod +x Skykeep-linux-x86_64.AppImage && ./Skykeep-linux-x86_64.AppImage` |

La AppImage se actualiza sola. Un `.deb` o `.rpm` te avisa cuando hay una versión nueva; instálala encima de la anterior.

<details>
<summary>Notas para Ubuntu, Fedora, openSUSE y Arch</summary>

- **Snap:** el segundo comando permite que Skykeep mantenga tu sesión abierta a través del llavero.
- **AppImage en Ubuntu:** necesita `libfuse2t64` una vez (`libfuse2` en 22.04).
- **Fotos del iPhone (HEIC) en Fedora y openSUSE:** estas distribuciones no incluyen el decodificador por motivos de patentes. En Fedora, activa RPM Fusion y ejecuta `sudo dnf install libheif-freeworld`; en openSUSE, añade Packman e instala `libheif1`.
- **openSUSE Tumbleweed:** `sudo zypper install --allow-unsigned-rpm ./Skykeep-linux-x86_64.rpm`
- **Arch:** para tener Drive y Fotos como carpetas, también `sudo pacman -S fuse3`.
</details>

### Android

Android 10 o posterior, ARM de 64 bits. Instálala con [Obtainium](https://apps.obtainium.imranr.dev/redirect?r=obtainium://add/https://github.com/YashwanthKamireddi/Skykeep), que la mantiene al día, o descarga el [APK](https://github.com/YashwanthKamireddi/Skykeep/releases/latest/download/Skykeep-android.apk).

### Iniciar sesión

Inicia sesión con tu cuenta de Apple y apruébalo en tu iPhone, iPad o Mac, igual que en icloud.com. ¿Usas la Protección de datos avanzada? Activa antes **Acceder a los datos de iCloud en la web** (iPhone: Ajustes › tu nombre › iCloud).

## Para desarrolladores

Skykeep es un motor en Rust con una ventana ligera de [Tauri](https://tauri.app) encima. Un mismo código cubre Windows y Linux en x86 y ARM, y la app de Android ejecuta el mismo motor a través de UniFFI. La arquitectura, cómo compilarlo y cómo contribuir están en el [README en inglés](README.md#how-its-built), [ARCHITECTURE.md](ARCHITECTURE.md) y [CONTRIBUTING.md](.github/CONTRIBUTING.md). Los informes de errores, los paquetes para tu distribución, las ideas de diseño y el código son bienvenidos; para preguntas e ideas está [Discussions](https://github.com/YashwanthKamireddi/Skykeep/discussions), y los problemas de seguridad van a un [informe privado](https://github.com/YashwanthKamireddi/Skykeep/security/advisories/new).

## Licencia

Skykeep es software libre y de código abierto bajo la [GPL-3.0](LICENSE). Las versiones de Windows siguen la [política de firma de código](CODE_SIGNING_POLICY.md).

Copyright (C) 2026 Yashwanth Kamireddi. Skykeep es una app independiente, no creada ni respaldada por Apple Inc. Apple, iCloud, iPhone, iPad y Mac son marcas comerciales de Apple Inc., registradas en EE. UU. y en otros países y regiones. El robot de Android se reproduce a partir de un trabajo creado y compartido por Google, y se usa según la licencia Creative Commons 3.0 Reconocimiento. Tux fue dibujado por Larry Ewing con The GIMP.
