//! Open and save through the desktop's own file chooser: the XDG desktop portal's FileChooser,
//! which is KDE's dialog on Plasma, GNOME's on GNOME, and whatever chooser the desktop has
//! set up elsewhere — the dialog every other app on that desktop shows.
//!
//! The dialog plugin's GTK chooser (rfd's gtk3 backend) goes through the portal only inside a
//! Flatpak: everywhere else it drew GTK 3's own dialog, foreign on Plasma. rfd's portal backend
//! is no answer, as it shows its message dialogs (send.rs, recover.rs, a library that will not
//! open) through `zenity`, which most desktops don't have: those would have gone missing.
//!
//! So the portal is asked here, over the session bus the app already shares (bus.rs), and the
//! GTK chooser stays for wherever no portal chooses files: no portal running, none of its
//! backends with a FileChooser (a bare window manager), or a portal too old to pick a folder.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use futures_util::StreamExt;
use zbus::zvariant::{OwnedValue, Value};

use crate::grants::Filter;

const DESTINATION: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const CHOOSER: &str = "org.freedesktop.portal.FileChooser";

/// What is asked for.
pub enum Ask<'a> {
    Open { multiple: bool, directory: bool },
    Save { name: Option<&'a str> },
}

/// The portal could not show a chooser: the GTK one is shown instead.
pub struct Unavailable;

/// The chooser's version, asked once a run; `None` where no portal chooses files.
static VERSION: tokio::sync::OnceCell<Option<u32>> = tokio::sync::OnceCell::const_new();
/// Each request's token, so its answer is told apart from another window's.
static NEXT: AtomicU32 = AtomicU32::new(0);

async fn version() -> Option<u32> {
    *VERSION
        .get_or_init(|| async {
            let bus = crate::bus::session().await?;
            let call = bus.call_method(
                Some(DESTINATION),
                PATH,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(CHOOSER, "version"),
            );
            // A portal started on demand answers in well under this; one that hangs leaves the
            // GTK chooser to show, once, rather than a click that opens nothing.
            let late = async_io::Timer::after(Duration::from_secs(3));
            futures_util::pin_mut!(call, late);
            let reply = match futures_util::future::select(call, late).await {
                futures_util::future::Either::Left((Ok(reply), _)) => reply,
                _ => return None,
            };
            let version: OwnedValue = reply.body().deserialize().ok()?;
            u32::try_from(version).ok()
        })
        .await
}

/// The paths the person chose (`None` when cancelled), or `Unavailable` when no portal
/// chooser could be shown.
pub async fn choose(
    title: &str,
    filters: &[Filter],
    ask: Ask<'_>,
) -> Result<Option<Vec<PathBuf>>, Unavailable> {
    let version = version().await.ok_or(Unavailable)?;
    // Choosing a folder came in the chooser's third version.
    if matches!(
        ask,
        Ask::Open {
            directory: true,
            ..
        }
    ) && version < 3
    {
        return Err(Unavailable);
    }
    let bus = crate::bus::session().await.ok_or(Unavailable)?;
    let sender = bus
        .unique_name()
        .ok_or(Unavailable)?
        .trim_start_matches(':')
        .replace('.', "_");
    let token = format!("skykeep{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let request = format!("{PATH}/request/{sender}/{token}");
    // Listened for before asking, so an answer that comes at once is not missed.
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.portal.Request")
        .and_then(|r| r.member("Response"))
        .and_then(|r| r.path(request.as_str()))
        .map(|r| r.build())
        .map_err(|_| Unavailable)?;
    let mut answers = zbus::MessageStream::for_match_rule(rule, &bus, Some(1))
        .await
        .map_err(|_| Unavailable)?;

    let mut options: HashMap<&str, Value> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    options.insert("modal", Value::from(true));
    let filters: Vec<(String, Vec<(u32, String)>)> = filters
        .iter()
        .map(|f| {
            (
                f.name.clone(),
                f.extensions
                    .iter()
                    .map(|e| (0u32, any_case_glob(e)))
                    .collect(),
            )
        })
        .collect();
    if !filters.is_empty() {
        options.insert("filters", Value::from(filters));
    }
    let method = match ask {
        Ask::Open {
            multiple,
            directory,
        } => {
            options.insert("multiple", Value::from(multiple));
            if directory {
                options.insert("directory", Value::from(true));
            }
            "OpenFile"
        }
        Ask::Save { name } => {
            if let Some(name) = name {
                options.insert("current_name", Value::from(name));
            }
            "SaveFile"
        }
    };
    // No parent window is named: the chooser is the desktop's own window, as GTK's was for
    // an open dialog here.
    bus.call_method(
        Some(DESTINATION),
        PATH,
        Some(CHOOSER),
        method,
        &("", title, options),
    )
    .await
    .map_err(|_| Unavailable)?;

    // However long the person takes.
    let answer = answers
        .next()
        .await
        .ok_or(Unavailable)?
        .map_err(|_| Unavailable)?;
    let (response, results): (u32, HashMap<String, OwnedValue>) =
        answer.body().deserialize().map_err(|_| Unavailable)?;
    match response {
        0 => {}
        1 => return Ok(None),
        // Ended some other way (the chooser failed): the GTK one instead.
        _ => return Err(Unavailable),
    }
    let uris = results
        .get("uris")
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| Vec::<String>::try_from(v).ok())
        .unwrap_or_default();
    let paths: Vec<PathBuf> = uris.iter().filter_map(|u| path_of(u)).collect();
    Ok((!paths.is_empty()).then_some(paths))
}

/// A `file://` URI's path, its escapes undone; anything else (a remote location) is not a
/// file on this computer.
fn path_of(uri: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
}

/// A file filter's pattern for an extension in any case: a glob is matched as typed, so `*.jpg`
/// left a camera's `IMG_1.JPG` greyed out. Each letter is offered both ways (`*.[jJ][pP][gG]`).
fn any_case_glob(extension: &str) -> String {
    let mut glob = String::from("*.");
    for c in extension.chars() {
        if c.is_ascii_alphabetic() {
            glob.push('[');
            glob.push(c.to_ascii_lowercase());
            glob.push(c.to_ascii_uppercase());
            glob.push(']');
        } else {
            glob.push(c);
        }
    }
    glob
}

#[cfg(test)]
mod tests {
    use super::path_of;
    use std::path::PathBuf;

    #[test]
    fn a_chosen_files_uri_is_its_path_and_nothing_else_is_a_path() {
        assert_eq!(
            path_of("file:///home/a/My%20Notes/caf%C3%A9.md"),
            Some(PathBuf::from("/home/a/My Notes/café.md"))
        );
        assert_eq!(
            path_of("file://localhost/tmp/x.vcf"),
            Some(PathBuf::from("/tmp/x.vcf"))
        );
        assert_eq!(
            path_of("file:///a/100%25.txt"),
            Some(PathBuf::from("/a/100%.txt"))
        );
        assert_eq!(path_of("sftp://host/a.txt"), None);
        assert_eq!(path_of("file://host/a.txt"), None);
        assert_eq!(path_of("file:///a/%zz"), None);
        assert_eq!(path_of("file:///a/%2"), None);
    }
}
