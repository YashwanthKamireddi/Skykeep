//! quince_thumbs.dll's version information: product "Skykeep" and the app's version (this
//! crate's version is kept at the app's by bump-version.py), as skykeep.exe carries from
//! tauri-build. SignPath signs only PE files whose ProductName and ProductVersion match the
//! release, and Windows shows them under the file's Properties › Details.

fn main() {
    #[cfg(windows)]
    windows_version_info();
}

#[cfg(windows)]
fn windows_version_info() {
    let version = std::env::var("CARGO_PKG_VERSION").expect("cargo sets the version");
    let number = |part: &str| {
        std::env::var(part)
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(0)
    };
    let (major, minor, patch) = (
        number("CARGO_PKG_VERSION_MAJOR"),
        number("CARGO_PKG_VERSION_MINOR"),
        number("CARGO_PKG_VERSION_PATCH"),
    );
    let rc = format!(
        r#"#include <winver.h>
VS_VERSION_INFO VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEOS VOS_NT_WINDOWS32
FILETYPE VFT_DLL
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "Skykeep"
      VALUE "FileDescription", "Skykeep File Explorer extension"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "quince_thumbs"
      VALUE "LegalCopyright", "GPL-3.0"
      VALUE "OriginalFilename", "quince_thumbs.dll"
      VALUE "ProductName", "Skykeep"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let file = out.join("version.rc");
    std::fs::write(&file, rc).expect("version.rc written");
    embed_resource::compile_for_cdylib(&file, embed_resource::NONE)
        .manifest_optional()
        .expect("the version resource compiles");
}
