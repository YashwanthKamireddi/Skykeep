//! Signing in and staying signed in: the session, two-factor codes, the heartbeat and sign-out.

use crate::accounts::{claim_library, claim_retrying, remove_account, CLAIM_WAITS};
use crate::commands::calendar_feeds::{load_subscriptions, Feeds};
use crate::commands::note_locks;
use crate::state::{session_facts, state_dir, Auth, Data, SessionFacts, UiResult};
use crate::{
    alerts, apps, backup, connections, data_access, dav, mount, photos, refresh, timing, words,
    ACCOUNT_KEY,
};
use quince_auth::{Client, SignInOutcome, TwoFactorOptions};
use quince_core::problem::{Kind, Problem};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{Emitter, Manager, State};
use tokio::sync::Mutex;

/// Clears the in-flight flag however the guarded block exits.
struct InFlight<'a>(&'a AtomicBool);

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    /// A stored session exists and is worth trying to resume.
    has_stored_session: bool,
    /// Apple's service map is loaded, i.e. we are actually signed in right now.
    signed_in: bool,
    /// The stored session's account is the one the library already belongs to: the library
    /// can open on what it holds at once, while the session is taken up again behind it.
    library_ready: bool,
    /// Signed in for as long as Skykeep runs only: no keyring would keep the session.
    not_kept: bool,
    /// The password is to be remembered on this computer, and whether one is.
    remember_password: bool,
    password_kept: bool,
    /// The Apple Account last signed in with here.
    apple_id: Option<String>,
}

#[tauri::command]
pub(crate) async fn auth_status(auth: State<'_, Auth>, data: State<'_, Data>) -> UiResult<Status> {
    timing::mark("auth_status asked");
    // Busy (a resume, a sign-in, the timer's check): what was last known, rather than a wait.
    let facts = session_facts(&auth).await;
    // Beside a sync pass, never in the writer's turn: asked on every report change in every
    // window, waiting behind a Photos store held each window's other reads behind it too
    // (desktop audit H1).
    let owner = data
        .0
        .read(|library| library.state(ACCOUNT_KEY))
        .await
        .ok()
        .flatten();
    timing::mark("auth_status answered");
    Ok(Status {
        has_stored_session: facts.has_stored_session,
        signed_in: facts.signed_in,
        library_ready: facts.has_stored_session
            && facts.account.is_some()
            && owner == facts.account,
        not_kept: facts.signed_in && facts.unsaved,
        remember_password: facts.remember_password,
        password_kept: facts.password_kept,
        apple_id: facts.apple_id,
    })
}

/// Try the stored session. `false` just means a sign-in is needed — not an error.
#[tauri::command]
pub(crate) async fn auth_resume(
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
) -> SignInResult<&'static str> {
    timing::mark("auth_resume asked");
    if LIVE.load(Ordering::SeqCst) {
        return Ok("library");
    }
    let outcome = {
        let mut client = changing_session(&auth.client).await;
        // Another window took the session up while this one waited for it (each window asks
        // as it opens): asking Apple again would only be a second wait.
        if LIVE.load(Ordering::SeqCst) {
            return Ok("library");
        }
        let outcome = resume_session(&mut client).await?;
        timing::mark("auth_resume: session resumed");
        if outcome == "library" {
            signed_in(&app, &mut client).await?;
            timing::mark("auth_resume: library claimed");
        }
        outcome
    };
    if outcome == "library" {
        folders_up(&app).await;
        timing::mark("auth_resume: folders up");
        backup::kick(&app);
    }
    Ok(outcome)
}

async fn resume_session(client: &mut Client) -> SignInResult<&'static str> {
    // Offline with a session kept opens the library (quince_auth::Client::reopen).
    Ok(match client.reopen().await.map_err(said)? {
        quince_auth::Reopen::Library => "library",
        quince_auth::Reopen::Code => "code",
        // Apple saying why (the account locked, say) is said in the window's sign-in notice,
        // never "Apple signed you out".
        quince_auth::Reopen::SignIn => match client.ended_because() {
            Some(why) => return Err(why.into()),
            None => "signin",
        },
    })
}

/// The folders on this computer brought up, once the library is the signed-in account's: they
/// are served by the session, so they are never up without one.
async fn folders_up(app: &tauri::AppHandle) {
    let app = app.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || mount::resume(&app)).await;
}

/// Emitted when a lapsed session signed itself back in only as far as Apple's code.
const NEEDS_CODE: &str = "quince://needs-code";

/// A session Apple will take back only with the password.
const NEEDS_SIGNIN: &str = "quince://needs-signin";

/// The session is open again: every window takes back what it said of a lapse.
const SIGNED_IN: &str = "quince://signed-in";

/// Make sure the session is alive before a refresh uses it, signing back in if it lapsed.
///
/// A window left open past the life of Apple's cookies, or of its session token, had every
/// refresh failing quietly from then on. Checked here, a lapse is mended before it is felt;
/// one that needs a code brings the code screen up instead.
pub(crate) async fn keep_signed_in(
    app: &tauri::AppHandle,
    client: &Arc<Mutex<Client>>,
) -> quince_auth::Kept {
    // Said once per lapse, not on every pass after it.
    static TOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    // And once per wait at icloud.com, apart from a lapse: one never hides the other.
    static TOLD_ICLOUD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    // The heartbeat, and the resume when Apple says the session lapsed, shared with the phone
    // and never hammering Apple (quince_auth::keep), with the client unlocked while Apple
    // answers: held across the request, every command and folder listing waited behind it.
    use quince_auth::Kept;
    let (kept, mut guard) = quince_auth::keep::ensure_session(client).await;
    match kept {
        Kept::SignedOut => {}
        // Apple wants a code before it trusts this computer again. None has been asked for:
        // the window says so calmly, and the code is sent once the person opens the code
        // screen from there — never pushed to their phone from a background pass.
        Kept::Code => {
            LIVE.store(false, Ordering::SeqCst);
            app.emit(NEEDS_CODE, ()).ok();
            if !TOLD.swap(true, std::sync::atomic::Ordering::Relaxed) {
                alerts::tell(
                    app,
                    alerts::Sender::Skykeep,
                    words::SIGN_IN_AGAIN.get(),
                    &words::sentences(words::GET_A_CODE.get(), words::STILL_HERE.get()),
                );
            }
        }
        // Apple will not take the session back without the password: every sync would fail
        // quietly from here on. The window says so where it is open, and the desktop once,
        // for someone with only the tray running.
        Kept::SignIn => {
            LIVE.store(false, Ordering::SeqCst);
            // With why, when Apple said more than "sign in again" (the account locked, say).
            let why = guard.ended_because().map(str::to_string);
            app.emit(NEEDS_SIGNIN, why.as_deref()).ok();
            if !TOLD.swap(true, std::sync::atomic::Ordering::Relaxed) {
                // Apple's own reason, when it gave one, is as Apple worded it.
                let body = words::sentences(
                    why.as_deref().unwrap_or(words::SIGNED_OUT.get()),
                    words::STILL_HERE.get(),
                );
                alerts::tell(
                    app,
                    alerts::Sender::Skykeep,
                    words::SIGN_IN_TO_KEEP.get(),
                    &body,
                );
            }
        }
        Kept::Alive => {
            if TOLD.swap(false, std::sync::atomic::Ordering::Relaxed) {
                app.emit(SIGNED_IN, ()).ok();
            }
            // New iCloud terms waiting at icloud.com (or the account to finish there): asked
            // again each pass, so the whole session opens by itself once the person has agreed
            // — one request every few minutes, and only while they are waiting. The session
            // and password stay as they are: signing in again would meet the same terms.
            if guard.waits_on_icloud_com() {
                drop(guard);
                let _ = quince_auth::keep::refresh_account(client).await;
                guard = client.lock().await;
            }
            if guard.waits_on_icloud_com() {
                // The window shows its own page for it; the desktop is told once, for someone
                // with only the tray running. Never "Apple signed you out": it did not.
                if !TOLD_ICLOUD.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    let (title, body) = if guard.standing() == quince_auth::state::Standing::Terms {
                        (&words::AGREE_TERMS, &words::AGREE_AT_ICLOUD)
                    } else {
                        (&words::FINISH_SETUP, &words::FINISH_AT_ICLOUD)
                    };
                    let body = words::sentences(body.get(), words::STILL_HERE.get());
                    alerts::tell(app, alerts::Sender::Skykeep, title.get(), &body);
                }
            } else {
                TOLD_ICLOUD.store(false, std::sync::atomic::Ordering::Relaxed);
            }
            // Keys that ran out while the approval still holds are attached again before the
            // pass needs them — never a prompt on the person's phone from here.
            drop(guard);
            data_access::check(app, client, data_access::Ask::Background).await;
        }
        // Not reaching Apple says nothing about the session.
        Kept::Away => {}
    }
    kept
}

/// A pass Apple answered "sign in again": the session renewed now (the pass marked it), so a
/// session over is said at once, and the refused services alone are passed again when the
/// renewal took, their reports put in place of the refused ones.
pub(crate) async fn again_if_renewed(
    app: &tauri::AppHandle,
    client: &Arc<Mutex<Client>>,
    data: &quince_sync::library_lock::LibraryLock,
    result: &mut refresh::Refresh,
    person: bool,
) {
    let refused = refresh::refused_services(&result.services);
    if refused.is_empty() {
        return;
    }
    // Passed again once the cookies have been renewed since this pass's were read (by any
    // look). Not yet: renewed now when that is due (sooner for someone pressing Sync Now);
    // otherwise Apple is asked nothing more for it, not even `/validate`.
    let moved = |c: &Client| c.session_generation() > result.generation;
    {
        let mut c = client.lock().await;
        if person && refresh::session_wide(&result.services) {
            c.session_refused_now(result.generation);
        }
        if moved(&c) || !c.session_renewal_due() {
            c.session_urgency_spent();
        }
        if !moved(&c) && !c.session_renewal_due() {
            return;
        }
    }
    if !moved(&*client.lock().await)
        && (keep_signed_in(app, client).await != quince_auth::Kept::Alive
            || !moved(&*client.lock().await))
    {
        return;
    }
    let again = refresh::some(client, data, &refused).await;
    for report in again.services {
        if let Some(slot) = result
            .services
            .iter_mut()
            .find(|r| r.service == report.service)
        {
            *slot = report;
        }
    }
    // What the second pass changed joins the first's, and its time; the whole library's
    // freshness is read again, not the retried services' alone.
    if let Some(more) = again.changed {
        let changed = result.changed.get_or_insert_with(Vec::new);
        for service in more {
            if !changed.contains(&service) {
                changed.push(service);
            }
        }
    }
    if let Some(more) = again.items {
        result
            .items
            .get_or_insert_with(Default::default)
            .extend(more);
    }
    result.took_ms = result.took_ms.saturating_add(again.took_ms);
    result.generation = again.generation;
    result.as_of = refresh::as_of(data, &result.services).await;
}

/// [`refresh::some`], with its refused services passed again once the session has been renewed
/// since they went out (by any pass): for passes started outside the window's own commands (a
/// push, Photos, data access opening). A pass of one service never renews the session itself
/// (one refusal may be that service's own); the next whole pass does when two or more refuse.
pub(crate) async fn refreshed_some(
    app: &tauri::AppHandle,
    client: &Arc<Mutex<Client>>,
    data: &quince_sync::library_lock::LibraryLock,
    services: &[&str],
) -> refresh::Refresh {
    let mut result = refresh::some(client, data, services).await;
    again_if_renewed(app, client, data, &mut result, false).await;
    result
}

/// Signed in, then the library made this account's. If it could not be, the reason is said and
/// the session kept, but not taken up (`LIVE` stays false): nothing is stored into a library the
/// account does not own (`still_owned`, and every pass's own owner check), so no one's data is
/// ever mixed, and the next start or window claims it again with no sign-in.
async fn signed_in(app: &tauri::AppHandle, client: &mut Client) -> Result<(), String> {
    signed_in_as(app, client, data_access::Ask::Background).await
}

/// [`signed_in`], saying who it was for: the person signing in by hand is an action of theirs,
/// and Advanced Data Protection's approval is asked for with it; a session taken up again at a
/// launch — perhaps at login, the window in the tray — asks Apple nothing about it.
async fn signed_in_as(
    app: &tauri::AppHandle,
    client: &mut Client,
    ask: data_access::Ask,
) -> Result<(), String> {
    // Signing out here, a library held for a moment (a reader still open on Windows, the
    // database busy) threw away a sign-in the person had just made, two-factor code and all,
    // and the next start asked for both again.
    claim_retrying(&CLAIM_WAITS, || claim_library(app, client)).await?;
    // The account's own subscriptions, now that its files are the ones in place.
    if app.try_state::<Feeds>().is_some() {
        load_subscriptions(app).await;
    }
    LIVE.store(true, Ordering::SeqCst);
    app.emit(SIGNED_IN, ()).ok();
    if let Some(auth) = app.try_state::<Auth>() {
        *auth
            .known
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = SessionFacts::of(client);
        // Under Advanced Data Protection, Notes, Reminders, Photos and iCloud Drive wait on an
        // approval on the person's devices: asked for when they sign in by hand, read from what
        // is held here otherwise — once the caller has let the session go, which this step
        // takes for itself.
        data_access::forget(app);
        let app = app.clone();
        let client = Arc::clone(&auth.client);
        tauri::async_runtime::spawn(async move {
            data_access::check(&app, &client, ask).await;
        });
    }
    Ok(())
}

/// The last sign-in step's problem as a report needs it ([`quince_auth::Error::detail`]): the
/// screen says it in plain words only, so the step and Apple's code are kept here for the
/// diagnostic report, whether or not the diagnostics log was on.
pub(crate) static SIGN_IN_PROBLEM: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// A sign-in step's error as the person reads it — its kind, for the window's words in their
/// language — its detail kept for the log and Report a Problem.
fn said(e: quince_auth::Error) -> Problem {
    let detail = e.detail();
    quiet!("sign-in: {detail}");
    *SIGN_IN_PROBLEM
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(detail);
    sign_in_problem(&e)
}

/// The kind of a sign-in step's error. The ones a person meets most have their own words in
/// every language; the rarer ones (a region move, a kind of account Skykeep doesn't speak) say
/// what to do in a sentence only the English has, and go as that.
pub(crate) fn sign_in_problem(e: &quince_auth::Error) -> Problem {
    use quince_auth::Error as E;
    let kind = match e {
        E::BadCredentials => Kind::BadCredentials,
        E::AccountLocked => Kind::AccountLocked,
        E::BadCode => Kind::BadCode,
        E::NoTrustToken | E::ReauthRequired => Kind::SignInAgain,
        E::Network(_) => Kind::Offline,
        E::Unavailable(_) => Kind::Busy,
        E::CoolingDown { .. } => Kind::CoolingDown,
        E::SignInUnavailable { .. } => Kind::SignInDown,
        E::RateLimited => Kind::SignInWait,
        E::RepairNeeded => Kind::AccountStep,
        // The Snap's own words name the command that lets it at the keyring.
        E::Keyring(_) if quince_auth::keyring_words_are_general() => Kind::Keyring,
        _ => Kind::Unknown,
    };
    let problem = Problem::new(kind, e.to_string());
    match e {
        E::CoolingDown { seconds } => problem.with("seconds", *seconds),
        E::RateLimited => problem.with("seconds", quince_auth::RATE_LIMIT_WAIT),
        E::SignInUnavailable { stage } => problem.with("stage", *stage),
        _ => problem,
    }
}

/// What a command that reaches the sign-in screens fails with: a [`Problem`], which the window
/// says in the reader's language (`messageOf`).
pub(crate) type SignInResult<T> = Result<T, Problem>;

/// The client held for a step that changes whose session this is: a sign-in, a code, a
/// sign-out, a resume. Taken after the session's look lock ([`Client::looking`]), so a look
/// asking Apple with the client unlocked (`quince_auth::keep::ensure_session`) is never
/// answered onto a session other than the one it asked about. Dropped, both go.
struct SessionChange<'a> {
    client: tokio::sync::MutexGuard<'a, Client>,
    _looking: tokio::sync::OwnedMutexGuard<()>,
}

impl std::ops::Deref for SessionChange<'_> {
    type Target = Client;
    fn deref(&self) -> &Client {
        &self.client
    }
}

impl std::ops::DerefMut for SessionChange<'_> {
    fn deref_mut(&mut self) -> &mut Client {
        &mut self.client
    }
}

async fn changing_session(client: &Mutex<Client>) -> SessionChange<'_> {
    let looking = client.lock().await.looking();
    let _looking = looking.lock_owned().await;
    SessionChange {
        client: client.lock().await,
        _looking,
    }
}

/// This process holds a signed-in session, its library claimed: a window opened now (an app's
/// own, from the tray or its launcher) is told so at once. Asking Apple again first, behind the
/// sign-in lock a running sync may hold, kept every app window waiting about five seconds.
static LIVE: AtomicBool = AtomicBool::new(false);

#[tauri::command]
pub(crate) async fn auth_sign_in(
    apple_id: String,
    password: String,
    remember: bool,
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
) -> SignInResult<&'static str> {
    // Reject rather than queue. A second attempt would mean a second code sent to the
    // user's devices and another step toward Apple's rate limit.
    if auth.signing_in.swap(true, Ordering::AcqRel) {
        return Err("Already signing in.".into());
    }
    let _guard = InFlight(&auth.signing_in);

    let mut client = changing_session(&auth.client).await;
    match client
        .sign_in_remembering(&apple_id, &password, remember)
        .await
    {
        Ok(SignInOutcome::Complete) => {
            signed_in_as(&app, &mut client, data_access::Ask::Person).await?;
            drop(client);
            folders_up(&app).await;
            Ok("complete")
        }
        Ok(SignInOutcome::NeedsTwoFactor) => Ok("needs_two_factor"),
        Err(e) => Err(said(e)),
    }
}

/// Settings › Privacy's Remember Password: off erases the one kept, at once.
#[tauri::command]
pub(crate) async fn auth_remember_password(
    remember: bool,
    auth: State<'_, Auth>,
) -> SignInResult<()> {
    let mut client = changing_session(&auth.client).await;
    client.remember_password_choice(remember).map_err(said)
}

#[tauri::command]
pub(crate) async fn auth_submit_code(
    code: String,
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
) -> SignInResult<()> {
    let mut client = changing_session(&auth.client).await;
    client.submit_two_factor(&code).await.map_err(said)?;
    signed_in_as(&app, &mut client, data_access::Ask::Person).await?;
    drop(client);
    folders_up(&app).await;
    Ok(())
}

/// Sign in with the security key Apple asked for (issue #591). The touch is waited for without
/// the sign-in lock, and for no longer than the key's own wait (or until Cancel), so nothing
/// else queues behind a key nobody touches.
#[tauri::command]
pub(crate) async fn auth_use_security_key(
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
) -> SignInResult<()> {
    let req = auth
        .client
        .lock()
        .await
        .security_key_challenge()
        .ok_or("Apple hasn't asked for a security key. Sign in again.")?;
    let asked = req.clone();
    let answer = tauri::async_runtime::spawn_blocking(move || quince_auth::fido::assert(&asked))
        .await
        .map_err(|e| e.to_string())??;
    let mut client = changing_session(&auth.client).await;
    client
        .submit_security_key(&req, &answer)
        .await
        .map_err(said)?;
    signed_in_as(&app, &mut client, data_access::Ask::Person).await?;
    drop(client);
    folders_up(&app).await;
    Ok(())
}

/// The wait for a touch given up: the key is told to stop, and `auth_use_security_key` returns.
#[tauri::command]
pub(crate) fn auth_cancel_security_key() {
    quince_auth::fido::cancel();
}

/// Where Apple can send a code, and whether it already pushed one.
/// A `trustedDeviceCount` of zero means nothing was sent and waiting is pointless.
#[tauri::command]
pub(crate) async fn auth_two_factor_options(
    auth: State<'_, Auth>,
) -> SignInResult<TwoFactorOptions> {
    let mut client = auth.client.lock().await;
    client.two_factor_options().await.map_err(said)
}

/// The code screen opened: Apple is asked for the code now, unless this sign-in already asked
/// (the person typed their password a moment ago). A lapse mended in the background leaves it
/// unasked, so nothing reaches the person's phone until they are here for it. `true` when Apple
/// opened the session with no code after all.
#[tauri::command]
pub(crate) async fn auth_request_code(
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
) -> SignInResult<bool> {
    let mut client = changing_session(&auth.client).await;
    let open = client.request_code().await.map_err(said)?;
    if open {
        signed_in_as(&app, &mut client, data_access::Ask::Person).await?;
        drop(client);
        folders_up(&app).await;
    }
    Ok(open)
}

#[tauri::command]
pub(crate) async fn auth_resend_code(auth: State<'_, Auth>) -> SignInResult<()> {
    let mut client = auth.client.lock().await;
    client.resend_to_devices().await.map_err(said)
}

#[tauri::command]
pub(crate) async fn auth_send_sms(phone_id: u64, auth: State<'_, Auth>) -> SignInResult<()> {
    let mut client = auth.client.lock().await;
    client.send_sms(phone_id).await.map_err(said)
}

#[tauri::command]
pub(crate) async fn auth_submit_sms_code(
    phone_id: u64,
    code: String,
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
) -> SignInResult<()> {
    let mut client = changing_session(&auth.client).await;
    client
        .submit_sms_code(phone_id, &code)
        .await
        .map_err(said)?;
    signed_in_as(&app, &mut client, data_access::Ask::Person).await?;
    drop(client);
    folders_up(&app).await;
    Ok(())
}

/// Signed out, keeping a copy of the account here or not, as the person chose.
///
/// Kept, everything stays as it was — the library, its caches, what waits to be sent — and is
/// there again when the account signs back in; another account signing in first finds it set
/// aside, not mixed in (see `claim_library`). Not kept, every record and cached file of the
/// account is removed from this computer. Either way nothing is deleted from iCloud.
#[tauri::command]
pub(crate) async fn auth_sign_out(
    keep: bool,
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
) -> UiResult<()> {
    // Connections go with the session, kept copy or not: no program keeps a way in, and what
    // waited for the person is denied (connections.rs).
    connections::signed_out(&app).await;
    // What is still being typed in any window is written down first, while the library is the
    // account's and the windows are there to answer: `close_all` below destroys the app
    // windows, and a note's last second of typing went with them (desktop audit C1).
    let windows = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        apps::flush_windows(&windows, &apps::every_window(&windows));
    })
    .await
    .ok();
    // The folders go with the session they were served by — before the auth lock is taken,
    // since what they are still answering may be waiting on it.
    LIVE.store(false, Ordering::SeqCst);
    // A notes password typed this session goes with the session.
    note_locks::forget_passwords();
    // Gone with the account: on Windows no longer in File Explorer either (mount::forget).
    let leaving = app.clone();
    tauri::async_runtime::spawn_blocking(move || mount::forget(&leaving))
        .await
        .map_err(|e| e.to_string())?;
    let mut client = changing_session(&auth.client).await;
    // Whatever the keyring says, the rest of signing out goes ahead: returning here left the
    // account's data on the computer. A locked keyring is erased once it answers (the store
    // notes the sign-out as owed and reads nothing until then); its trouble is told at the end.
    let signed_out = client.sign_out().map_err(|e| e.to_string());
    data_access::forget(&app);
    // Hidden locks, and the photo links (the session's) go, whether the copy is kept or not:
    // kept, Hidden stayed open for whoever used the computer next.
    photos::forget_links();
    if keep {
        let data = app.state::<Data>();
        let marked = data.0.lock().await.set_signed_out(true);
        if let Err(e) = marked {
            quiet!("the copy kept could not be marked signed out: {e}");
        }
    } else {
        let data = app.state::<Data>();
        let mut library = data.0.lock().await;
        // The passwords of its calendar accounts go with it.
        dav::forget_secrets(&app, &library);
        // The screens' readers let go of the file before it is deleted.
        data.0.forget_readers();
        let removed = remove_account(&mut library, &state_dir(&app));
        // Its subscriptions went with its files: none left in memory to show or fetch.
        app.state::<Feeds>().subs.lock().await.clear();
        drop(library);
        drop(client);
        let app = app.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || mount::forget_thumbnails(&app)).await;
        removed?;
    }
    // Every app's window goes with the account: the one sign-in is Skykeep's own window's,
    // where Settings were.
    apps::close_all(&app);
    signed_out
}

/// Keep the session warm.
///
/// Apple resets auth cookies after a long idle gap, so a session left untouched can die well
/// before its nominal life. Roughly hourly contact is what keeps it alive in practice; 45
/// minutes leaves margin without being chatty enough to look like polling.
pub(crate) fn spawn_heartbeat(client: Arc<Mutex<Client>>) {
    tauri::async_runtime::spawn(async move {
        const INTERVAL: Duration = Duration::from_secs(45 * 60);
        // The session that lapsed, by its token: not pinged again — but a new one, signed in
        // since, is. Ended at the first lapse instead, a tray left running for weeks never kept
        // the next sign-in warm.
        let mut lapsed: Option<Option<String>> = None;
        loop {
            tokio::time::sleep(INTERVAL).await;
            let mut token = None;
            // Asked with the client unlocked (quince_auth::keep::heartbeat): a ping on a slow
            // network held every command and folder listing for up to a minute.
            let pinged = quince_auth::keep::heartbeat(&client, |c| {
                let session = c.session();
                token = session.session_token.clone();
                worth_a_ping(session.webservices.is_some(), &token, lapsed.as_ref())
            })
            .await;
            // A lapsed session is expected roughly every two months. The UI discovers it on
            // next use and asks for a code; nothing to do here but stop pinging a dead one.
            // A transient error is not proof of that, so only a clean `false` counts. Each
            // ping also writes the session again if a keyring would not take it before.
            match pinged {
                Some(Ok(false)) => lapsed = Some(token),
                Some(Ok(true)) => lapsed = None,
                Some(Err(_)) | None => {}
            }
        }
    });
}

/// Whether the heartbeat pings the session now: signed in, and not the one that lapsed.
fn worth_a_ping(signed_in: bool, token: &Option<String>, lapsed: Option<&Option<String>>) -> bool {
    signed_in && lapsed != Some(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sign-in errors a person meets most go to the window as kinds, said in their
    /// language; a wait carries its seconds for the countdown. The rest keep their English.
    #[test]
    fn sign_in_errors_cross_as_their_kinds() {
        use super::sign_in_problem;
        use super::Kind;
        use quince_auth::Error as E;
        let kind = |e: E| sign_in_problem(&e).kind;
        assert_eq!(kind(E::BadCredentials), Kind::BadCredentials);
        assert_eq!(kind(E::AccountLocked), Kind::AccountLocked);
        assert_eq!(kind(E::BadCode), Kind::BadCode);
        assert_eq!(kind(E::ReauthRequired), Kind::SignInAgain);
        assert_eq!(kind(E::NoTrustToken), Kind::SignInAgain);
        assert_eq!(kind(E::Unavailable(503)), Kind::Busy);
        assert_eq!(kind(E::RateLimited), Kind::SignInWait);
        let asked = sign_in_problem(&E::RateLimited);
        assert_eq!(
            asked.params.get("seconds"),
            Some(&quince_auth::RATE_LIMIT_WAIT.into()),
            "the button is held from then, not from the next press"
        );
        assert_eq!(kind(E::Moved), Kind::Unknown);
        let wait = sign_in_problem(&E::CoolingDown { seconds: 30 });
        assert_eq!(wait.kind, Kind::CoolingDown);
        assert_eq!(wait.params.get("seconds"), Some(&30.into()));
        assert_eq!(wait.detail, E::CoolingDown { seconds: 30 }.to_string());
    }

    /// After a lapse the heartbeat waits for a new sign-in, and keeps that one warm.
    #[test]
    fn the_heartbeat_comes_back_for_the_next_sign_in() {
        let old = Some("old".to_string());
        assert!(worth_a_ping(true, &old, None));
        assert!(
            !worth_a_ping(true, &old, Some(&old)),
            "the lapsed one rests"
        );
        assert!(
            worth_a_ping(true, &Some("new".into()), Some(&old)),
            "a new one is kept warm"
        );
        assert!(!worth_a_ping(false, &None, None));
    }
}
