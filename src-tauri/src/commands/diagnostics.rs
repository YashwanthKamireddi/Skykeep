//! Diagnostics and problem reports.

use crate::commands::auth::SIGN_IN_PROBLEM;
use crate::state::{downloads, Data, UiResult};
use crate::{crash, diagnostics, report, system};
use tauri::State;

/// A plain report of how this install is doing, for a bug report: versions, the system, and
/// each service's last sync and last error — never a name, an address, or anything from a
/// note, card or file. Written to Downloads for the person to read and send themselves;
/// Quince sends nothing anywhere.
#[tauri::command]
pub(crate) async fn diagnostics_save(
    app: tauri::AppHandle,
    data: State<'_, Data>,
) -> UiResult<String> {
    let out = diagnostic_text(&app, &data, true).await?;
    let dir = downloads(&app)?;
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| e.to_string())?;
    let path = dir.join(format!(
        "Skykeep diagnostics {}.txt",
        jiff::Zoned::now().strftime("%Y-%m-%d %H.%M")
    ));
    tokio::fs::write(&path, out)
        .await
        .map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

/// The diagnostic report's text: the system (system.rs), each service's last sync and error,
/// and, with `crashes`, the newest crash reports (Report a Problem carries those as files of
/// their own).
async fn diagnostic_text(app: &tauri::AppHandle, data: &Data, crashes: bool) -> UiResult<String> {
    let health = {
        let library = data.0.lock().await;
        library.sync_health().map_err(|e| e.to_string())?
    };
    // Addresses and ids that an error might quote are taken out.
    let scrub = |t: &str| -> String {
        t.split_whitespace()
            .map(|w| {
                if w.contains('@') || w.len() > 24 && w.chars().any(|c| c.is_ascii_digit()) {
                    "[…]"
                } else {
                    w
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut out = String::new();
    use std::fmt::Write as _;
    let _ = writeln!(out, "Skykeep diagnostic report");
    for (label, value) in system::facts(app).await {
        let _ = writeln!(out, "{label}: {value}");
    }
    let _ = writeln!(out, "Written: {}", jiff::Timestamp::now());
    let _ = writeln!(out, "\nSync, by service:");
    for h in &health {
        let when = h
            .last_synced_at
            .and_then(|t| jiff::Timestamp::from_second(t).ok())
            .map_or_else(|| "never".into(), |t| t.to_string());
        let _ = writeln!(
            out,
            "  {:10} last synced {when}{}",
            h.service,
            h.last_error
                .as_deref()
                .map(|e| format!(" — last error: {}", scrub(e)))
                .unwrap_or_default()
        );
    }
    let sign_in = SIGN_IN_PROBLEM
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    if let Some(problem) = sign_in {
        let _ = writeln!(out, "\nLast sign-in problem: {}", scrub(&problem));
    }
    // The latest crashes, as crash.rs wrote them.
    let recent = if crashes {
        crash::recent(3)
    } else {
        Vec::new()
    };
    if !recent.is_empty() {
        // A crash's text can quote the home folder, the user's name and a file it was working
        // on: taken out as Report a Problem takes them out of the same reports.
        let person = report::Scrub::here(app);
        let _ = writeln!(out, "\nLatest crashes ({}):", recent.len());
        for c in &recent {
            let _ = writeln!(out, "\n{}", person.text(&scrub_lines(c, &scrub)));
        }
    }
    Ok(out)
}

/// Report a Problem's Review: every file the report will hold, made and scrubbed now and kept
/// for Save (report.rs), so what the person reads is what is saved. `area` is the part's key
/// (report.rs `AREAS`).
#[tauri::command]
pub(crate) async fn report_prepare(
    area: String,
    summary: String,
    app: tauri::AppHandle,
    data: State<'_, Data>,
) -> UiResult<Vec<report::Part>> {
    let diagnostic = diagnostic_text(&app, &data, false).await?;
    let scrub = report::Scrub::here(&app);
    let area = report::area_name(&area).to_string();
    crate::cpu::run(move || report::prepare(report::Words { area, summary }, &diagnostic, &scrub))
        .await
}

/// Report a Problem's Save: the files Review showed, zipped into the Skykeep folder in
/// Downloads and shown in the file manager, and the bug form opened, filled in. A recording
/// for the report ends here.
#[tauri::command]
pub(crate) async fn report_save(app: tauri::AppHandle) -> UiResult<report::Saved> {
    use tauri_plugin_opener::OpenerExt;
    let downloads = downloads(&app)?;
    let version = app.package_info().version.to_string();
    let facts = system::facts(&app).await;
    let fact = |label: &str| {
        facts
            .iter()
            .find(|(l, _)| *l == label)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let system = [fact("System"), fact("Desktop"), fact("Installed from")]
        .into_iter()
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let system = report::Scrub::here(&app).text(&system);
    let (saved, url) =
        crate::cpu::run(move || report::save(&report::folder(&downloads), &version, &system))
            .await??;
    // A recording made for this report has done its work: it ends with the report saved. One
    // the person started with SKYKEEP_LOG runs on.
    if diagnostics::status().by == Some(diagnostics::By::Recording) {
        diagnostics::record_stop();
    }
    // Shown and opened as conveniences: the zip is saved whether or not either works.
    let _ = app.opener().reveal_item_in_dir(&saved.path);
    let _ = app.opener().open_url(url, None::<&str>);
    Ok(saved)
}

/// Settings' Record: diagnostics on while the person makes a problem happen again, for at most
/// `diagnostics::RECORD_FOR` and never past this run (diagnostics.rs).
#[tauri::command]
pub(crate) fn diagnostics_record_start() -> diagnostics::Status {
    diagnostics::record_start()
}

/// Settings' Stop: diagnostics off now.
#[tauri::command]
pub(crate) fn diagnostics_record_stop() -> diagnostics::Status {
    diagnostics::record_stop()
}

/// Whether diagnostics are on, why, and for how much longer.
#[tauri::command]
pub(crate) fn diagnostics_record_status() -> diagnostics::Status {
    diagnostics::status()
}

/// `scrub` line by line, so a crash report keeps its shape.
fn scrub_lines(text: &str, scrub: &dyn Fn(&str) -> String) -> String {
    text.lines().map(scrub).collect::<Vec<_>>().join("\n")
}
