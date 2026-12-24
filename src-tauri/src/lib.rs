//! Skykeep on the desktop: every command, the windows, the tray and the start. The program
//! itself (main.rs) only makes Tauri's context and calls [`run`].

/// What went wrong in the background, never with anything of the person's in it — no names,
/// record ids, addresses or Apple's answers: on the terminal in a development build, and in the
/// diagnostics log while the person has it on (`diagnostics::quiet`), so a report shows it.
macro_rules! quiet {
    ($($t:tt)*) => {
        $crate::diagnostics::quiet(concat!(file!(), ":", line!()), format_args!($($t)*))
    };
}

// The parts that need nothing of the app's state, in a crate of their own (crates/quince-desktop)
// so this one compiles in less time; here under their old names.
#[cfg(windows)]
use quince_desktop::win_events;
#[cfg(target_os = "linux")]
use quince_desktop::{bus, coredumps, notices};
// Whether this copy is an MSIX package's (the Microsoft Store), and its app IDs if so.
use quince_desktop::package;
use quince_desktop::{
    clipboard, diagnostics, fetching, grants, guard, hello, links, power, system, timing, words,
};

mod accounts;
mod alerts;
mod appearance;
mod apps;
mod backup;
mod cli;
mod commands;
// Other programs using the library through Skykeep: the broker, its channel, `skykeep mcp`.
mod connections;
mod contacts_merge;
mod cpu;
mod crash;
mod data_access;
mod dav;
mod dav_cards;
mod dav_tasks;
mod drive_watch;
mod export;
mod first_show;
use quince_backup::folder_download;
mod hour_cycle;
mod intake;
mod launcher;
/// The library behind one lock: shared with the phone's engine (crates/quince-sync).
pub use quince_sync::library_lock;
mod login;
mod migrate;
mod mount;
mod mount_photos;
mod outbox;
mod phone;
#[cfg(target_os = "linux")]
mod phone_icons;
#[cfg(target_os = "linux")]
mod phone_media;
#[cfg(target_os = "linux")]
mod phone_reply;
mod photo_cache;
mod photos;
#[cfg(windows)]
mod thumbs;
#[cfg(target_os = "linux")]
use quince_media::poster;
#[cfg(not(target_os = "linux"))]
mod poster {
    //! Elsewhere than Linux there is no GStreamer to read a frame with: Apple's own poster stands.

    /// Whether a frame can be read from a video here at all: if not, none is fetched to try.
    pub const READS_FRAMES: bool = false;

    pub fn first_seen_frame(_path: &std::path::Path) -> Result<Option<Vec<u8>>, String> {
        Ok(None)
    }
}
mod push;
mod quit;
mod recover;
mod refresh;
mod report;
mod rollback;
mod scheme;
use quince_backup::saving;
mod send;
// Skykeep's results in GNOME's and KDE's own search, on the session bus.
#[cfg(target_os = "linux")]
mod search_provider;
mod settings;
mod start;
mod startup_guard;
mod state;
// Each app its own taskbar button on Windows, and the jump list's tasks.
#[cfg(windows)]
mod taskbar;
mod tray;
mod updates;
mod video;
mod webkit_env;
mod windows;

use crate::commands::auth::spawn_heartbeat;
use crate::commands::calendar::{spawn_holidays, Occasions};
use crate::commands::calendar_feeds::{spawn_subscriptions, Feeds};
use crate::commands::contacts::{contact_photo, image_type, Photo};
use crate::commands::drive::{drive_thumb_part, drive_thumb_shown, thumb_type};
use crate::commands::notes::{
    note_media_inline, note_media_shown, note_media_thumb, note_part, note_thumb_part,
};
use crate::commands::reminders::{reminder_image_part, reminder_image_shown};
use crate::commands::sync::spawn_auto_sync;
use crate::quit::end;
#[cfg(unix)]
use crate::quit::shutdown;
use crate::scheme::photo_guid;
use crate::start::{
    cannot_start, enough_open_files, folder_problem, keep_private, library_problem, open_library,
    read_session, return_freed_memory,
};
use crate::state::{state_dir, Auth, Data, SessionFacts, SYNCED};
use crate::tray::{build_tray, tray_reachable};
use crate::webkit_env::{app_cache, paint_without_gpu, smooth_video, steady_drawing};
use crate::windows::{make_main, show_when_ready, window_state_kept, LAUNCHED_AS_APP};
use quince_auth::Client;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{Emitter, Manager};
use tokio::sync::Mutex;

pub(crate) use quince_backup::names::{attachment_name, media_file_id};

/// Whose data the library holds: a hash of Apple's account id, never the id itself.
/// Where the library names whose it is (shared with the queue that checks it).
pub use quince_sync::queue::ACCOUNT_KEY;

pub use quince_sync::queue::account_tag;

use quince_sync::queue::asked_as;

pub(crate) use quince_backup::fetch::move_into_place;

/// Every command the windows can call, named once: the invoke handler is made from this list
/// (`main`), and so is the test that keeps each command's future small (`command_futures`).
macro_rules! with_commands {
    ($($then:tt)*) => {
        $($then)*![
                data_access::data_access_status,
                data_access::data_access_ask,
                commands::account::account_refresh,
                grants::pick_open,
                grants::pick_save,
                export::library_export_start,
                export::library_export_cancel,
                export::library_export_reveal,
                outbox::outbox_status,
                outbox::outbox_resend,
                outbox::outbox_discard,
                outbox::outbox_wake,
                appearance::system_contrast,
                appearance::system_accent,
                appearance::system_single_click,
                hour_cycle::system_hour_cycle,
                hour_cycle::time_format_set,
                appearance::window_theme,
                appearance::window_zoom,
                commands::settings::network_reach,
                updates::update_status,
                updates::update_check,
                updates::update_apply,
                updates::update_open_release,
                updates::update_later,
                updates::update_auto_set,
                updates::update_typing,
                apps::window_flushed,
                commands::auth::auth_status,
                commands::auth::auth_resume,
                commands::auth::auth_sign_in,
                commands::auth::auth_submit_code,
                commands::auth::auth_two_factor_options,
                commands::auth::auth_use_security_key,
                commands::auth::auth_cancel_security_key,
                commands::auth::auth_resend_code,
                commands::auth::auth_request_code,
                commands::auth::auth_send_sms,
                commands::auth::auth_submit_sms_code,
                commands::auth::auth_sign_out,
                commands::account::account_unsent,
                commands::search::search_everything,
                apps::app_open,
                apps::settings_open,
                launcher::launcher_summary,
                apps::app_reveal,
                intake::intake_pending,
                backup::backup_status,
                backup::backup_set,
                backup::backup_set_shared,
                backup::free_up_plan,
                backup::free_up_start,
                backup::free_up_stop,
                backup::free_up_drive_plan,
                backup::free_up_drive_start,
                backup::backup_reveal,
                intake::intake_capture_close,
                intake::intake_open_main,
                login::login_item_status,
                settings::local_storage,
                settings::local_storage_clear,
                settings::alerts_shown,
                mount::drive_kept,
                mount::drive_keep,
                login::login_item_set,
                login::login_start_in_tray_set,
                login::login_item_answered,
                commands::account::account_services,
                commands::account::account_info,
                commands::settings::settings_get,
                commands::settings::settings_set,
                commands::settings::sync_apps,
                commands::settings::sync_app_set,
                commands::settings::language_set,
                commands::sync::sync_all,
                commands::sync::sync_some,
                commands::sync::sync_status,
                commands::calendar::calendar_sync,
                commands::calendar::calendar_events,
                commands::calendar::event_save,
                commands::calendar::event_alerts,
                commands::calendar::event_guests,
                commands::calendar::calendar_inbox,
                commands::calendar::event_reply,
                commands::calendar::inbox_dismiss,
                commands::calendar::event_repeat,
                commands::calendar::calendar_set_default,
                commands::calendar::event_free,
                commands::calendar::event_attachments,
                commands::calendar::event_attachment_open,
                commands::calendar::event_attach_file,
                commands::calendar::event_detach,
                commands::calendar::event_delete,
                commands::calendar::calendar_create,
                commands::calendar::calendar_update,
                commands::calendar::calendar_delete,
                commands::calendar::calendar_list,
                commands::calendar::calendar_search,
                commands::calendar_feeds::calendar_subscriptions,
                commands::calendar_feeds::calendar_subscribe,
                commands::calendar_feeds::calendar_subscription_update,
                commands::calendar_feeds::calendar_unsubscribe,
                dav::dav_accounts,
                dav::dav_refresh,
                dav::dav_remove,
                dav::nextcloud_begin,
                dav::nextcloud_reopen,
                dav::nextcloud_finish,
                dav::nextcloud_cancel,
                dav::caldav_add,
                dav::carddav_add,
                dav::dav_show_contacts,
                dav::dav_hide_contacts,
                dav::dav_books,
                commands::calendar_feeds::calendar_subscription_refresh,
                commands::reminders::reminder_lists,
                commands::reminders::reminder_groups,
                commands::reminders::reminder_sections,
                commands::reminders::reminders_search,
                commands::reminders::reminder_counts,
                commands::reminders::reminders_in,
                commands::reminders::reminders_due_between,
                commands::reminders::reminder_create,
                commands::reminders::reminder_delete,
                commands::reminders::reminder_undelete,
                commands::reminders::reminders_completed_count,
                commands::reminders::reminder_clear_completed,
                commands::reminders::reminder_edit,
                commands::reminders::reminders_smart,
                commands::reminders::reminder_list_create,
                commands::reminders::reminder_list_rename,
                commands::reminders::reminder_list_delete,
                commands::reminders::reminder_list_colour,
                commands::reminders::reminder_list_sort,
                commands::reminders::reminder_list_emblem,
                commands::reminders::reminder_reorder,
                commands::notes::note_folders,
                commands::notes::note_folder_create,
                commands::notes::note_folder_rename,
                commands::notes::note_folder_delete,
                commands::notes::note_body,
                commands::notes::note_row,
                commands::notes::note_export_markdown,
                commands::notes::note_runs,
                commands::notes::note_table,
                commands::notes::note_table_set_cell,
                commands::window::window_ready,
                photos::photos_counts,
                photos::photos_albums,
                photos::photo_play,
                mount::drive_folder_status,
                mount::drive_folder_set,
                mount::drive_folder_open,
                mount::photos_folder_status,
                mount::photos_folder_set,
                mount::photos_folder_open,
                mount::drive_folder_move,
                mount::photos_folder_move,
                photos::photo_video_turn,
                photos::photo_video_zoom,
                photos::photos_set_flag,
                photos::photos_shared_albums,
                photos::photos_shared_album_add,
                photos::photos_album_restore,
                photos::photos_album_put_back,
                photos::photos_download,
                photos::photos_downloads_unfinished,
                photos::photos_download_forget,
                photos::photos_library,
                photos::photos_set_library,
                photos::photos_unlock_hidden,
                photos::photos_lock_hidden,
                photos::photos_hello_available,
                photos::photos_unlock_hidden_hello,
                photos::photos_prepare,
                photos::photos_index,
                photos::photos_months,
                photos::photos_page,
                photos::photos_get,
                photo_cache::photos_cache_status,
                photo_cache::photos_cache_set,
                video::video_base,
                video::video_support,
                commands::window::window_tint,
                commands::window::window_fullscreen,
                photos::photos_upload,
                photos::photos_upload_cancel,
                photos::photos_album_create,
                photos::photos_album_rename,
                photos::photos_album_delete,
                photos::photos_album_add,
                photos::photos_album_remove,
                photos::photo_set_text,
                photos::photo_set_rating,
                photos::photo_set_keywords,
                photos::photo_open_map,
                photos::photo_set_date,
                photos::photo_download,
                photos::photo_copy,
                commands::notes::note_attachment_info,
                commands::notes::note_pictures,
                commands::notes::note_attachment_open,
                commands::diagnostics::diagnostics_save,
                commands::diagnostics::diagnostics_record_start,
                commands::diagnostics::diagnostics_record_stop,
                commands::diagnostics::diagnostics_record_status,
                commands::diagnostics::report_prepare,
                commands::diagnostics::report_save,
                commands::files::download_reveal,
                commands::notes::note_save,
                commands::notes::note_create,
                commands::notes::note_delete,
                commands::notes::note_move,
                commands::notes::note_pin,
                commands::notes::notes_in,
                commands::notes::notes_search,
                commands::notes::note_counts,
                commands::contacts::contacts_list,
                commands::contacts::contacts_get,
                commands::contacts::contact_save,
                commands::contacts::contact_lists,
                commands::contacts::contacts_export,
                commands::contacts::contacts_import,
                commands::contacts::contact_me,
                commands::contacts::contact_set_me,
                commands::contacts::contact_list_write,
                commands::contacts::contact_delete,
                commands::contact_addresses::contact_addresses,
                commands::contact_addresses::contact_address_edit,
                contacts_merge::contacts_duplicates,
                contacts_merge::contacts_merge,
                contacts_merge::contacts_merge_undo,
                commands::note_locks::note_unlock,
                commands::note_locks::note_lock_hint,
                commands::note_locks::note_lock_forget,
                apps::note_window_open,
                commands::note_locks::note_attach_file,
                commands::note_locks::note_attach_preview,
                commands::note_locks::note_paste_picture,
                commands::note_locks::note_attach_enabled,
                commands::reminder_details::reminder_detail,
                commands::reminder_details::reminder_more,
                commands::reminder_details::reminders_ending,
                commands::reminder_details::reminder_marks,
                commands::reminder_details::reminder_extras,
                commands::reminder_details::reminder_tags,
                commands::reminder_details::reminders_tagged,
                commands::reminder_details::reminder_smart_lists,
                commands::reminder_details::reminders_in_smart_list,
                commands::reminder_details::reminder_smart_rules,
                commands::reminder_details::reminder_smart_list_save,
                commands::reminder_details::reminder_smart_list_delete,
                commands::reminder_details::reminder_tag_add,
                commands::reminder_details::reminder_tag_remove,
                commands::reminder_details::reminder_url_set,
                commands::reminder_details::reminder_early_alert_set,
                commands::reminder_details::reminder_section_create,
                commands::reminder_details::reminder_section_rename,
                commands::reminder_details::reminder_section_delete,
                commands::reminder_details::reminder_sections_order,
                phone::phone_view,
                phone::phone_set_enabled,
                phone::phone_apps,
                phone::phone_set_previews,
                phone::phone_reply_info,
                phone::phone_reply_send,
                phone::phone_reply_close,
                phone::phone_app_set_allowed,
                phone::phone_pair,
                phone::phone_cancel_pair,
                commands::reminder_details::reminder_section_move,
                commands::drive::drive_sync_folder,
                commands::drive::drive_children,
                commands::drive::drive_download,
                commands::drive::drive_download_items,
                commands::drive::drive_download_cancel,
                commands::drive::drive_downloads_unfinished,
                commands::drive::drive_download_forget,
                commands::drive_upload::drive_upload,
                commands::drive::drive_create_folder,
                commands::drive::drive_rename,
                commands::drive::drive_delete,
                commands::drive::drive_trash,
                commands::drive::drive_recents,
                commands::drive::storage_info,
                commands::drive::drive_copy,
                clipboard::clipboard_read,
                clipboard::clipboard_paste,
                commands::drive::drive_thumbnails,
                commands::drive::drive_trash_out,
                commands::drive_upload::drive_upload_cancel,
                commands::drive::drive_move,
                commands::drive::drive_item,
                commands::reminders::reminder_set_done,
                commands::reminders::reminder_set_repeat,
                connections::connections_list,
                connections::connections_add,
                connections::connections_rename,
                connections::connections_set_level,
                connections::connections_set_options,
                connections::connections_pause,
                connections::connections_resume,
                connections::connections_remove,
                connections::connections_approvals,
                connections::connections_decide,
                connections::connections_activity,
                connections::connections_undo,
                connections::connections_clear_activity,
                connections::connections_dav_status,
                connections::connections_dav_set_port,
        ]
    };
}

/// Skykeep, from its first line to its last: the program (main.rs) calls this and nothing else.
///
/// `context` is Tauri's, made by `tauri::generate_context!` in main.rs: it holds the window's
/// built files, so a rebuilt interface compiles that one small file again, not the whole app.
/// It is made where it always was, after the start has set up the environment below. A function
/// pointer, not a generic: generic, all of this would be compiled in main.rs instead.
pub fn run(context: fn() -> tauri::Context<tauri::Wry>) {
    // First, before any thread: how freed memory goes back to the system (#11).
    return_freed_memory();
    // Every panic written down from the first line on, where the person can find it: a release
    // build has no console to print one to (crash.rs).
    crash::install();
    enough_open_files();
    // Another program reading Reminders, Calendar or Notes (`--reminders-today`, cli.rs): the
    // answer from the library on disk, and this launch ends before anything else starts.
    // A create asked for wrongly is refused here too, before a Skykeep is started for it.
    let args: Vec<String> = crate::cli::args().collect();
    // `skykeep mcp`, started by an AI app: an MCP server on stdin and stdout, handing every
    // request to the Skykeep running (connections.rs). Nothing else of the app starts in this
    // process, and nothing but the protocol is ever written to stdout.
    if args.get(1).map(String::as_str) == Some("mcp") {
        std::process::exit(connections::mcp());
    }
    if let Some(code) = cli::answer(&args).or_else(|| cli::refused(&args)) {
        std::process::exit(code);
    }
    // The uninstaller's last word (packaging/windows/installer-hooks.nsh): iCloud Drive no
    // longer a cloud folder in File Explorer. Nothing else is started.
    #[cfg(windows)]
    if crate::cli::args().any(|a| a == "--forget-cloud-folders") {
        mount::forget_on_uninstall();
        return;
    }
    // On Windows, an update that never got as far as coming up, twice in a row, is put back:
    // this launch opens the version kept from before instead, and ends here (rollback.rs).
    rollback::at_launch();
    // Started by an update: the version it replaced finishes exiting first, so this launch is
    // not handed to it as a second one (single instance, below).
    updates::after_update();
    // On Windows, before anything else: a window WebView2 cannot draw is offered its repair,
    // never a launch that ends in nothing (startup_guard.rs).
    startup_guard::ensure_webview();
    timing::start();
    login::note_launch();
    steady_drawing();
    paint_without_gpu();
    smooth_video();
    // From an AppImage: HEIC photos through the HEVC decoder it carries (quince-media's
    // appimage.rs), set before libheif is first used and before any thread starts.
    #[cfg(target_os = "linux")]
    quince_media::appimage::use_bundled_heif_plugins();
    // After those above (they set the environment, which only a single thread may) and
    // before anything opens the library, the webview its storage, or the window-state plugin
    // its file: the folders moved from the old identifier, or — if they could not be — this
    // launch run under the old one, from them as they are (migrate.rs).
    let mut context = context();
    let current = context.config().identifier.clone();
    let identifier = migrate::at_launch(&current);
    timing::mark("identifier settled");
    if identifier != current {
        context.config_mut().identifier = identifier;
    }
    // On Windows, before any window: everything from here on is Skykeep's on the taskbar, as
    // its Start-menu shortcut is, and the jump list is written (taskbar.rs).
    #[cfg(windows)]
    taskbar::claim(&current);
    // The name the desktop knows the main window by: on Wayland GTK sends the program name as
    // the window's app ID, which was the binary's ("quince-app") — so a taskbar or dock could
    // not match it to Skykeep's launcher entry, its name or its icon. Named for the identifier,
    // it is the launcher's own ID (each app's window says its own; apps.rs).
    #[cfg(target_os = "linux")]
    {
        glib::set_prgname(Some(context.config().identifier.as_str()));
        glib::set_application_name("Skykeep");
    }
    tauri::Builder::default()
        // One Quince at a time: opening it again brings back the one already running, which
        // may be sitting in the tray with its window closed.
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            timing::mark("handed a launch");
            // A file opened with Skykeep, or a quick capture (`--new reminder`): handled
            // here, in the one already running.
            if intake::arrived(app, &args, std::path::Path::new(&cwd), false) {
                return;
            }
            // `--app notes` from a launcher entry: that app's window, in this same process.
            match apps::asked(&args) {
                Some(key) => apps::open(app, key),
                None => {
                    apps::open_skykeep(app);
                }
            }
        }))
        // Each window — the library, and every app's own — reopens at the size and place it was
        // left, as Apple's apps do. Not whether it shows: that stays Skykeep's (hidden at
        // login, shown once drawn).
        .plugin({
            // Never restored by the plugin while a window is being made: it does that inside
            // Tauri's window-ready hook, with Tauri's plugin lock held, and a size or place that
            // differs from the one made sends Windows' WM_WINDOWPOSCHANGED back through that
            // same lock: the app froze for good. Reopened after it was let go (apps::KEPT) at
            // the smallest size, Reminders never came back, or drew nothing (#62; upstream
            // tauri-apps/plugins-workspace#2088, open). Each window is restored by
            // `restore_window_state` right after it is made, outside that lock.
            let mut kept = tauri_plugin_window_state::Builder::default()
                .with_state_flags(window_state_kept())
                // Every note's own window is one to the plugin: a note opened in a window comes
                // up where the last one was, as on a Mac, and nothing is kept per note.
                .map_label(|label| {
                    if apps::is_note_window(label) {
                        apps::NOTE_WINDOW
                    } else {
                        label
                    }
                })
                .skip_initial_state(apps::NOTE_WINDOW)
                .skip_initial_state("main")
                .skip_initial_state(intake::CAPTURE_WINDOW)
                .skip_initial_state("reply");
            for (key, _) in apps::APPS {
                kept = kept.skip_initial_state(&apps::label(key));
            }
            kept.build()
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        // Skykeep's own updates (updates.rs). Driven from Rust only: the window is granted none
        // of the plugin's commands (capabilities/default.json).
        .plugin(tauri_plugin_updater::Builder::new().build())
        // The window shows Quince and nothing else. A link to anywhere outside it — a phone
        // number, an address, a web page in a note or an event — goes to the app this
        // computer uses for it. Followed in place, a `tel:` link replaced the whole window
        // with "URL can't be shown", and there was no way back. Only the kinds a person means
        // by "a link" go out (links.rs): a `file:` or `search-ms:` link in a shared note is
        // someone else's choice, and the opener would run it.
        // The system's date locale (LC_TIME before LANG), known to every window before its first
        // line runs: read later, a Calendar opened with the language's week (Sunday for en_US)
        // and redrew a moment after with LC_TIME's (Monday for en_GB), a visible flip.
        .plugin(
            tauri::plugin::Builder::<tauri::Wry, ()>::new("time-locale")
                // And its clock, 12- or 24-hour (hour_cycle.rs), for the same reason: Calendar's
                // first frame is in the desktop's clock, not the language's.
                .js_init_script(format!(
                    "window.__timeLocale = {}; window.__hourCycle = {};",
                    serde_json::to_string(&appearance::system_time_locale())
                        .unwrap_or_else(|_| "null".into()),
                    serde_json::to_string(
                        &hour_cycle::system_now().map(hour_cycle::HourCycle::name)
                    )
                    .unwrap_or_else(|_| "null".into())
                ))
                .build(),
        )
        .plugin(
            tauri::plugin::Builder::<tauri::Wry, ()>::new("links")
                .on_navigation(|webview, url| {
                    // The app's own page only: Windows serves it as tauri.localhost. Any other
                    // address on this computer (a server some other program runs on localhost)
                    // is somewhere else, opened outside; only a development build, whose page
                    // comes from the dev server, counts localhost as its own.
                    match links::navigation(url, cfg!(debug_assertions)) {
                        links::Navigation::Inside => true,
                        links::Navigation::Outside => {
                            use tauri_plugin_opener::OpenerExt;
                            if let Err(e) = webview
                                .app_handle()
                                .opener()
                                .open_url(url.as_str(), None::<&str>)
                            {
                                quiet!("a link could not be opened: {e}");
                            }
                            false
                        }
                        links::Navigation::Refused => {
                            quiet!("a link of a kind Skykeep does not open: {}", url.scheme());
                            false
                        }
                    }
                })
                .on_webview_ready(|webview| {
                    app_cache(&webview);
                    // A page whose process dies is loaded again, not left blank (recover.rs).
                    recover::watch(&webview);
                })
                .build(),
        )
        // Closing the window hides it rather than quitting, so reminders still ring. Quit is
        // in the tray. Where no tray could be made, or none is shown (tray_reachable), there
        // is nowhere to come back from, so there closing quits as it always did.
        // Files dropped on a window are the person's to hand over: granted to the commands
        // that read them (grants.rs) here, before the page hears of the drop.
        .on_webview_event(|_, event| {
            if let tauri::WebviewEvent::DragDrop(drop) = event {
                grants::dropped(drop);
            }
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::DragDrop(drop) = event {
                grants::dropped(drop);
            }
            // A window gone for good: the update notice, if it showed it, moves to another.
            if let tauri::WindowEvent::Destroyed = event {
                first_show::settle(window.label());
                updates::put_away(window.app_handle(), window.label());
            }
            // Coming back to a window is when a change made elsewhere is looked for at once.
            if let tauri::WindowEvent::Focused(true) = event {
                push::wake();
                dav::focused(window.label());
            }
            // Heard by a click on the tray, which closes the window only when it is in front.
            if let tauri::WindowEvent::Focused(focused) = event {
                if window.label() == "main" {
                    apps::main_focused(*focused);
                }
            }
            // The whole-library window is put away, as the engine keeps running behind the
            // tray. An app's own window is put away too, so opening it again is instant rather
            // than a new web view built from nothing — and given back for good once it has
            // gone unused for a while, so six put-away windows do not sit on memory.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // A note's own window is closed for real whether or not there is a tray: it is
                // one note, opened again from its list in a moment.
                let note = apps::is_note_window(window.label());
                if note || !tray_reachable(window.app_handle()) {
                    // Closed for real, so the page is asked to write down what is typed in it
                    // first, off the main thread (its answer comes through the main loop), and
                    // the window destroyed once it has or the wait is up. Let close at once, a
                    // note's last second of typing went with it (desktop audit C1).
                    api.prevent_close();
                    let app = window.app_handle().clone();
                    let label = window.label().to_string();
                    std::thread::spawn(move || {
                        apps::flush_windows(&app, std::slice::from_ref(&label));
                        if let Some(w) = app.get_webview_window(&label) {
                            #[cfg(windows)]
                            if note {
                                taskbar::unname_window(&w);
                            }
                            w.destroy().ok();
                        }
                    });
                    return;
                }
                if window.label() == "main" {
                    api.prevent_close();
                    // Put away as the apps' windows are (apps::KEPT): reopened soon it is back
                    // at once, and after that its web view is given back. Kept for good, it
                    // held about 190 MB in the tray all day (#11).
                    window.hide().ok();
                    apps::put_away(window);
                    updates::put_away(window.app_handle(), window.label());
                } else if window.label().starts_with("app-") {
                    api.prevent_close();
                    window.hide().ok();
                    apps::put_away(window);
                    updates::put_away(window.app_handle(), window.label());
                }
            }
        })
        // Images are served, not messaged. `quince://photo/<contact id>` is loaded by the
        // webview itself, which is what keeps a scrolling list cheap.
        .register_asynchronous_uri_scheme_protocol("quince", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            // Every answer carries the same guard (links.rs): its bytes are never sniffed into
            // something active, and never run as a page of their own.
            let responder = links::Guarded(responder);
            // WebKitGTK reads `quince://photo/<id>` with "photo" as the host, while Tauri's
            // own helper produces `quince://localhost/photo/<id>`. Accept either, rather than
            // depending on which one the caller happened to build.
            let uri = request.uri();
            let wanted = photo_guid(uri.host(), uri.path());
            let attachment = note_part(uri.path());
            let note_thumb = note_thumb_part(uri.path());
            let reminder_image = reminder_image_part(uri.path());
            let drive_thumb = drive_thumb_part(uri.path());
            // A drawing's ink for a dark page, rather than a light one.
            let ink_dark = uri.path().ends_with("drawing-dark");
            // A note's picture as the note draws it, rather than whole.
            let inline = uri.path().ends_with("/inline");
            let picture = photos::requested(uri.path());
            let fit = photos::requested_fit(uri.path());
            let queued = photos::requested_upload(uri.path());
            // Counted as the grid's when it is a grid-sized picture or a thumbnail, else as
            // something opened (quince_record).
            let why = if fit
                .as_ref()
                .is_some_and(|(_, long, _)| *long <= photo_cache::THUMB_STEP)
                || picture
                    .as_ref()
                    .is_some_and(|(_, size)| *size == photos::Size::Thumb)
                || drive_thumb.is_some()
                || note_thumb.is_some()
            {
                quince_record::Why::Grid
            } else {
                quince_record::Why::Opened
            };
            tauri::async_runtime::spawn(quince_record::because(why, async move {
                // A file on its way into Photos, small, for the upload panel.
                if let Some(id) = queued {
                    let response = match photos::upload_picture(&app, &id).await {
                        Ok(bytes) => tauri::http::Response::builder()
                            .status(200)
                            .header("Content-Type", image_type(&bytes))
                            .body(bytes),
                        Err(_) => tauri::http::Response::builder()
                            .status(404)
                            .body(Vec::new()),
                    };
                    responder.respond(response.unwrap_or_default());
                    return;
                }
                // A photo's picture made the size it is shown at.
                if let Some((id, long, marked)) = fit {
                    let response = match photos::fitted(&app, &id, long).await {
                        Ok(bytes) => tauri::http::Response::builder()
                            .status(200)
                            .header("Content-Type", image_type(&bytes))
                            .header("Cache-Control", photos::fit_cache(marked))
                            .body(bytes),
                        Err(_) => tauri::http::Response::builder()
                            .status(404)
                            .body(Vec::new()),
                    };
                    responder.respond(response.unwrap_or_default());
                    return;
                }
                // A photo's picture: from the disk cache, or fetched from Apple once and kept.
                if let Some((id, size)) = picture {
                    let response = match photos::picture(&app, &id, size).await {
                        Ok(bytes) => tauri::http::Response::builder()
                            .status(200)
                            .header("Content-Type", photos::content_type(&bytes, size))
                            .header("Cache-Control", "private, max-age=86400")
                            .body(bytes),
                        Err(_) => tauri::http::Response::builder()
                            .status(404)
                            .body(Vec::new()),
                    };
                    responder.respond(response.unwrap_or_default());
                    return;
                }
                // A Drive file's thumbnail, from the cache on disk.
                if let Some(file) = drive_thumb {
                    let response = match drive_thumb_shown(&app, &file).await {
                        Ok(bytes) => tauri::http::Response::builder()
                            .status(200)
                            .header("Content-Type", thumb_type(&bytes))
                            .header("Cache-Control", "private, max-age=86400")
                            .body(bytes),
                        Err(_) => tauri::http::Response::builder()
                            .status(404)
                            .body(Vec::new()),
                    };
                    responder.respond(response.unwrap_or_default());
                    return;
                }
                // A picture attached to a reminder.
                if let Some(id) = reminder_image {
                    let response = match reminder_image_shown(&app, &id).await {
                        Ok(bytes) => tauri::http::Response::builder()
                            .status(200)
                            .header("Content-Type", image_type(&bytes))
                            .header("Cache-Control", "private, max-age=86400")
                            .body(bytes),
                        Err(_) => tauri::http::Response::builder()
                            .status(404)
                            .body(Vec::new()),
                    };
                    responder.respond(response.unwrap_or_default());
                    return;
                }
                // A note's small picture in the list: from what is kept, or none.
                if let Some(id) = note_thumb {
                    let response = match note_media_thumb(&app, &id).await {
                        Ok(bytes) => tauri::http::Response::builder()
                            .status(200)
                            .header("Content-Type", image_type(&bytes))
                            .header("Cache-Control", "private, max-age=86400")
                            .body(bytes),
                        Err(_) => tauri::http::Response::builder()
                            .status(404)
                            .body(Vec::new()),
                    };
                    responder.respond(response.unwrap_or_default());
                    return;
                }
                // A note's picture, or the rendering of a document or film in it.
                if let Some((id, part)) = attachment {
                    let shown = if inline {
                        note_media_inline(&app, &id).await
                    } else {
                        note_media_shown(&app, &id, part, ink_dark).await
                    };
                    let response = match shown {
                        Ok(bytes) => tauri::http::Response::builder()
                            .status(200)
                            .header("Content-Type", image_type(&bytes))
                            .header("Cache-Control", "private, max-age=86400")
                            .body(bytes),
                        Err(_) => tauri::http::Response::builder()
                            .status(404)
                            .body(Vec::new()),
                    };
                    responder.respond(response.unwrap_or_default());
                    return;
                }
                let Some(guid) = wanted else {
                    responder.respond(
                        tauri::http::Response::builder()
                            .status(404)
                            .body(Vec::new())
                            .unwrap_or_default(),
                    );
                    return;
                };
                match contact_photo(&app, &guid).await {
                    Ok(Photo { bytes, durable }) => responder.respond(
                        tauri::http::Response::builder()
                            .status(200)
                            .header("Content-Type", image_type(&bytes))
                            // A picture with a signature cannot change without the signature
                            // changing too, so the webview may hold it. One without can change
                            // under us, so it is only held long enough to scroll a list.
                            .header(
                                "Cache-Control",
                                if durable {
                                    "private, max-age=604800"
                                } else {
                                    "private, max-age=300"
                                },
                            )
                            .body(bytes)
                            .unwrap_or_default(),
                    ),
                    Err(_) => responder.respond(
                        tauri::http::Response::builder()
                            .status(404)
                            .body(Vec::new())
                            .unwrap_or_default(),
                    ),
                }
            }));
        })
        .setup(|app| {
            timing::mark("setup");
            video::serve(app.handle().clone());
            let dir = state_dir(app.handle());
            keep_private(&dir);
            // A second Skykeep the session bus could not stop (there is none): it ends here,
            // before it touches the library, sends anything or mounts a folder.
            static HELD: std::sync::OnceLock<library_lock::Hold> = std::sync::OnceLock::new();
            match library_lock::hold_or_mark(&dir) {
                Ok(Some(lock)) => {
                    let _ = HELD.set(lock);
                }
                Ok(None) => {
                    eprintln!("Skykeep is already running.");
                    // Handed over, not a start that failed (rollback.rs).
                    rollback::ended();
                    std::process::exit(0);
                }
                // Neither a lock nor its stand-in: never run beside another unseen.
                Err(why) => cannot_start(&dir, &why),
            }
            // Before anything reaches Apple, so a run with diagnostics on has all of it.
            diagnostics::start(&dir);
            // What was downloaded and why (quince_record), kept beside the library: read once
            // here, written each minute it changed and as Skykeep ends.
            let record = dir.join("download-record.json");
            quince_record::RECORD.load(&record);
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                    if let Err(e) = quince_record::RECORD.save(&record) {
                        quiet!("download record: {e}");
                    }
                }
            });
            crash::settle(&dir);
            crash::begin();
            // The session and the library, read and opened away from the main thread: a locked
            // keyring waits up to a minute on its unlock prompt, and a library migrating after
            // an update copies itself aside first. Done here, the window appeared only after
            // both, and a second launch was handed to a Skykeep that showed nothing. Both are
            // in place at once instead, each held by what opens it, so everything that needs
            // them (every command, the outbox, the passes) waits its turn on the lock it
            // already takes, and nothing sees them half made.
            let client = match Client::unread(&dir) {
                Ok(client) => Arc::new(Mutex::new(client)),
                Err(quince_auth::Error::Io(e)) => cannot_start(&dir, &folder_problem(&e)),
                Err(e) => cannot_start(&dir, &e.to_string()),
            };
            let reading = Arc::clone(&client)
                .try_lock_owned()
                .expect("a client made a line above has no other holder");
            app.manage(Auth {
                client: Arc::clone(&client),
                signing_in: AtomicBool::new(false),
                known: std::sync::Mutex::new(SessionFacts::default()),
                read: AtomicBool::new(false),
            });
            let (shared, opening) = match library_lock::LibraryLock::opening(dir.clone()) {
                Ok(pair) => pair,
                Err(e) => cannot_start(&dir, &library_problem(&e)),
            };
            app.manage(Data(shared));
            read_session(app.handle().clone(), dir.clone(), reading);
            open_library(app.handle().clone(), dir.clone(), opening);
            // The run before ended without quitting: what the system recorded of it, kept as a
            // crash note. On Windows, its event log (win_events.rs).
            #[cfg(windows)]
            if let (Some(since), Some(folder)) =
                (crash::unclean_since_start(), crash::notes_folder())
            {
                win_events::note_after_unclean(folder, since);
            }
            // On Linux, what systemd-coredump and the journal recorded of it (coredumps.rs).
            #[cfg(target_os = "linux")]
            if let (Some(since), Some(folder)) =
                (crash::unclean_since_start(), crash::notes_folder())
            {
                coredumps::note_after_unclean(folder, since);
            }
            // The sender of edits made offline, started once what it sends with — the session
            // and the library — is in place: started first, its opening pass found neither and
            // its task died, and nothing waiting was sent all session.
            outbox::start(app.handle().clone());
            // Connections: other programs on this computer asking through the private channel,
            // answered by the broker on this same library and outbox.
            connections::serve(app.handle(), &dir);
            appearance::watch(app.handle().clone());
            // Skykeep's own updates: how it was installed decides whether it updates itself.
            app.manage(updates::Updates::new(
                updates::this_install(app.handle()),
                &updates::load_prefs(app.handle()),
            ));
            updates::spawn(app.handle().clone());
            // A photo cache past what this computer can spare now — the disk filled since —
            // is brought back under its budget first thing.
            let trim = app.handle().clone();
            tauri::async_runtime::spawn_blocking(move || photos::trim_cache(&trim));
            // And the caches beside it, each to a size of its own (photo_cache::SIDE).
            photo_cache::keep_side_caches(app.handle());
            // Logging out or shutting down ends the app with a signal, not through its own
            // quit, and a crash ends it with neither: either way the iCloud Drive folder is
            // let go of first, never left behind answering "Transport endpoint is not
            // connected".
            #[cfg(unix)]
            {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    use tokio::signal::unix::{signal, SignalKind};
                    let (Ok(mut term), Ok(mut int), Ok(mut hup)) = (
                        signal(SignalKind::terminate()),
                        signal(SignalKind::interrupt()),
                        signal(SignalKind::hangup()),
                    ) else {
                        return;
                    };
                    // The first: ended as Quit ends it. A second while that is under way (Ctrl-C
                    // pressed again): ended at once.
                    let mut first = true;
                    loop {
                        tokio::select! {
                            _ = term.recv() => {}
                            _ = int.recv() => {}
                            _ = hup.recv() => {}
                        }
                        if !first {
                            // SAFETY: ends the process at once; nothing after it runs.
                            unsafe { libc::_exit(130) };
                        }
                        first = false;
                        let app = handle.clone();
                        std::thread::spawn(move || shutdown(&app, 0));
                    }
                });
                let before = std::panic::take_hook();
                std::panic::set_hook(Box::new(move |info| {
                    // Only a panic that ends Skykeep lets the folders go: one on the main
                    // thread. Elsewhere it ends its own thread or is caught — a Drive folder
                    // request (fuse.rs `guarded`), a command, a library change rolled back —
                    // and Skykeep goes on; the hook runs before any catch, and unmounted both
                    // folders for each of those, the very request the catch was there to
                    // survive included.
                    // The report is written first (crash.rs, in `before`), and the folders
                    // are given at most three seconds: a folder busy in the file manager is
                    // detached rather than waited on, so the crash is never a hang.
                    before(info);
                    if std::thread::current().name() == Some("main") {
                        mount::release_within(std::time::Duration::from_secs(3));
                    }
                }));
            }
            app.manage(Occasions {
                feed: Mutex::new((None, Vec::new())),
            });
            spawn_holidays(app.handle().clone());
            app.manage(Feeds {
                subs: Mutex::new(Vec::new()),
            });
            spawn_subscriptions(app.handle().clone());
            dav::spawn(app.handle().clone());
            spawn_heartbeat(Arc::clone(&client));
            push::spawn(app.handle().clone(), Arc::clone(&client));
            spawn_auto_sync(app.handle().clone(), client);
            // Each service's part of a pass, told to the open screens as it is stored.
            let landing = app.handle().clone();
            refresh::on_landed(move |service, changed, items| {
                let app = landing.clone();
                tauri::async_runtime::spawn(async move {
                    // Its freshness for every screen; a read again only for its own, only when
                    // it stored something — and of only the items it changed, when known.
                    let status =
                        refresh::status_landed(&app.state::<Data>().0, service, changed, items)
                            .await;
                    app.emit(SYNCED, status).ok();
                });
            });
            // In the desktop's own search (GNOME Shell, KRunner) for as long as it runs.
            #[cfg(target_os = "linux")]
            {
                search_provider::serve(app.handle().clone());
                if login::search_only() {
                    search_provider::end_when_idle(app.handle().clone());
                }
            }
            alerts::spawn(app.handle().clone());
            alerts::spawn_events(app.handle().clone());
            // The iPhone's notifications, when the person turned them on (phone.rs).
            phone::resume(app.handle());
            backup::init(app.handle());
            #[cfg(windows)]
            {
                send::offer_in_send_to();
                alerts::offer_answers();
            }
            if let Err(e) = build_tray(app) {
                quiet!("no tray on this desktop, so closing the window quits: {e}");
            }
            let launched: Vec<String> = crate::cli::args().collect();
            let here = std::env::current_dir().unwrap_or_default();
            // Started to open a file, or for a quick capture: that window is what shows.
            if intake::arrived(app.handle(), &launched, &here, true) {
                LAUNCHED_AS_APP.store(true, Ordering::SeqCst);
            } else if let Some(key) = apps::asked(&launched) {
                LAUNCHED_AS_APP.store(true, Ordering::SeqCst);
                apps::open(app.handle(), key);
            }
            // The whole-library window, unless this launch is one app's or one file's: then it is
            // made when it is first asked for (the tray, its launcher), about half a second the
            // first time and at once after. Made hidden beside the app's window instead, it kept a
            // second web view of about 115 MB all day for people who never opened it (#11);
            // every window takes up the session itself (App.tsx), so nothing waited on it.
            if !LAUNCHED_AS_APP.load(Ordering::SeqCst) {
                make_main(app.handle());
            }
            show_when_ready(app.handle());
            timing::mark("setup done");
            // Started hidden (at login, or for desktop search) no window comes to mark the start
            // done: setup finished is the start finished.
            if login::background() || login::search_only() {
                crash::started();
            }
            // Photos uploads a quit left half done carry on.
            photos::work(app.handle().clone());
            Ok(())
        })
        .invoke_handler(with_commands!(tauri::generate_handler))
        .build(context)
        .unwrap_or_else(|e| startup_guard::failed(&e))
        .run(|_app, event| {
            // The last window given back (put away, then closed for good — see apps::put_away)
            // is not the app ending: it goes on behind the tray, ringing alerts and keeping
            // the library current. Quit, a logout or a signal ends it through `shutdown`;
            // with no tray to come back from, closing the window still quits.
            if let tauri::RunEvent::ExitRequested {
                code: None, api, ..
            } = &event
            {
                if tray_reachable(_app) {
                    api.prevent_exit();
                    return;
                }
            }
            // The iCloud Drive folder goes with the app: left mounted, it would answer
            // nothing ("Transport endpoint is not connected").
            if let tauri::RunEvent::Exit = event {
                end(_app, 0);
            }
        });
}

/// Every command's future, measured: the window starts each one on the main thread, and Tauri
/// passes its future by value through several frames there before the runtime puts it on the
/// heap, wrapping it twice on the way (each wrapper about doubles it). A 45 KB future was 275 KB
/// by then, and on Windows' 1 MiB main stack the first sync after signing in overflowed it
/// (#434, #444, #512). The main stack is 8 MiB on Windows now as on Linux and macOS
/// (build.rs); this keeps the futures from growing back into it. A command over the limit
/// boxes what it awaits that is heavy (as `refresh::run` does).
#[cfg(test)]
mod command_futures {
    /// What a command answers with, sized: for an async command, its future.
    trait Answer<Args> {
        fn size(&self) -> usize;
    }

    macro_rules! arity {
        ($($a:ident),*) => {
            impl<F, R, $($a),*> Answer<($($a,)*)> for F
            where
                F: Fn($($a),*) -> R,
            {
                fn size(&self) -> usize {
                    std::mem::size_of::<R>()
                }
            }
        };
    }
    arity!();
    arity!(A);
    arity!(A, B);
    arity!(A, B, C);
    arity!(A, B, C, D);
    arity!(A, B, C, D, E);
    arity!(A, B, C, D, E, G);
    arity!(A, B, C, D, E, G, H);
    arity!(A, B, C, D, E, G, H, I);
    arity!(A, B, C, D, E, G, H, I, J);
    arity!(A, B, C, D, E, G, H, I, J, K);
    arity!(A, B, C, D, E, G, H, I, J, K, L);

    macro_rules! sizes {
        ($($($part:ident)::+),* $(,)?) => {
            vec![$((stringify!($($part)::+), Answer::size(&super::$($part)::+))),*]
        };
    }

    /// Tokio's own line for a future too big to move around (it boxes larger ones as they
    /// are spawned), far under what a start has to spare. The largest command is about 10 KB.
    /// The sizes are the same in a test build as in a release one.
    const LIMIT: usize = 16 * 1024;

    #[test]
    fn every_command_future_is_small() {
        let mut all: Vec<(&str, usize)> = with_commands!(sizes);
        all.sort_by_key(|(_, size)| std::cmp::Reverse(*size));
        let over: Vec<String> = all
            .iter()
            .filter(|(_, size)| *size > LIMIT)
            .map(|(name, size)| format!("{name}: {size} bytes"))
            .collect();
        assert!(
            over.is_empty(),
            "over {LIMIT} bytes: {over:?}; largest: {:?}",
            &all[..all.len().min(5)]
        );
    }
}
