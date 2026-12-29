//! The account: who it is, its services, and what is still waiting to be sent.

use crate::commands::auth::again_if_renewed;
use crate::commands::sync::told;
use crate::state::{session_facts, state_dir, Auth, Data, SessionFacts, UiResult, SYNCED};
use crate::{alerts, data_access, mount, refresh};
use quince_auth::state::Standing;
use serde::Serialize;
use std::sync::Arc;
use tauri::{Emitter, State};

/// What of the signed-in account's has not reached Apple yet: asked before a sign-out, so a
/// choice to keep nothing on this computer is made knowing what it loses.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Unsent {
    /// Changes queued for Apple (a reminder ticked offline, say).
    changes: usize,
    /// Files written in the iCloud Drive folder and not yet uploaded.
    files: usize,
    /// Photos added and not yet uploaded.
    photos: usize,
    /// Files in the iCloud Drive folder kept on this computer only (scratch-like names, never
    /// sent): not waiting for iCloud, but lost all the same if the copy here is removed.
    local: usize,
}

#[tauri::command]
pub(crate) async fn account_unsent(
    app: tauri::AppHandle,
    data: State<'_, Data>,
) -> UiResult<Unsent> {
    let (changes, photos) = data
        .0
        .read(|library| Ok((library.outbox_count()?, library.unfinished_uploads()?.len())))
        .await
        .map_err(|e| e.to_string())?;
    Ok(Unsent {
        changes,
        photos,
        files: mount::unsent_files(&state_dir(&app), false),
        local: mount::local_only_files(&state_dir(&app)),
    })
}

/// Services Apple advertises for this account, for the sidebar.
/// Who is signed in, as Apple names them: for the account in the sidebar and in Settings.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AccountInfo {
    name: Option<String>,
    email: Option<String>,
    /// `false` when the account keeps its data from the web: nothing can be read until
    /// the person turns on "Access iCloud Data on the Web".
    web_access_allowed: Option<bool>,
    /// Advanced Data Protection.
    data_protection: Option<bool>,
    /// Apple has new iCloud terms waiting to be agreed to at icloud.com; until then it opens
    /// only part of a web session and nothing can be read (issue #5).
    terms_update_needed: bool,
    /// Apple wants the account finished at icloud.com first.
    repair_needed: bool,
    /// The person's own card, when it has a photo: theirs to show as the account's picture,
    /// served like any contact's.
    photo_contact: Option<String>,
}

#[tauri::command]
pub(crate) async fn account_info(
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<AccountInfo> {
    // The picture is the person's own card's — the card Contacts marks as theirs.
    // Read beside a sync pass (asked after every pass in every window; see `auth_status`).
    let photo_contact = data
        .0
        .read(|library| {
            Ok(library
                .state(quince_icloud::contacts::ME_KEY)
                .ok()
                .flatten()
                .filter(|guid| !guid.is_empty())
                .filter(|guid| library.contact_photo_source(guid).ok().flatten().is_some()))
        })
        .await
        .ok()
        .flatten();
    // Never behind the session's lock: see `session_facts`.
    let s = session_facts(&auth).await;
    Ok(AccountInfo {
        name: s.name,
        email: s.email,
        web_access_allowed: s.web_access_allowed,
        data_protection: s.data_protection,
        terms_update_needed: s.terms_update_needed,
        repair_needed: s.repair_needed,
        photo_contact,
    })
}

/// Ask Apple for the account again — the person agreed to new iCloud terms at icloud.com, or
/// turned on Access iCloud Data on the Web, and pressed Try Again — then read everything that
/// was waiting on it.
#[tauri::command]
pub(crate) async fn account_refresh(
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<AccountInfo> {
    quince_auth::keep::refresh_account(&auth.client)
        .await
        .map_err(|e| e.to_string())?;
    let client = Arc::clone(&auth.client);
    // The person pressed Try Again: Advanced Data Protection's approval is asked for with it,
    // as at a sign-in, once Apple lets the account be read. Its answer can also be that web
    // access is still off, so where the account stands is read after it.
    if client.lock().await.standing() == Standing::Open {
        data_access::check(&app, &client, data_access::Ask::Person).await;
    }
    let open = {
        let client = client.lock().await;
        *auth
            .known
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = SessionFacts::of(&client);
        client.standing() == Standing::Open
    };
    if open {
        let mut result = refresh::all(&client, &data.0).await;
        again_if_renewed(&app, &client, &data.0, &mut result, true).await;
        alerts::changed();
        app.emit(SYNCED, told(&result)).ok();
    }
    account_info(auth, data).await
}

#[tauri::command]
pub(crate) async fn account_services(auth: State<'_, Auth>) -> UiResult<Vec<String>> {
    // Apple's list is kept with the session, so it is known before the session is taken up
    // again: never a wait behind the lock a resume or a sync's heartbeat holds.
    Ok(session_facts(&auth).await.services)
}
