//! Text put on the desktop's clipboard on Wayland with no window of ours focused (an iPhone
//! notification's Copy code, pressed while Skykeep sits in the tray): through the clipboard
//! manager protocol (data-control), as a focused window's own clipboard (GTK's) cannot. Both
//! versions are spoken: `ext-data-control` (the standard one: KDE, Hyprland, Sway, niri, cosmic)
//! and wlr's older one. GNOME offers neither; there [`set_text`] says so by answering false.

/// Text, in the order apps prefer to be asked for it.
const TEXT: [&str; 5] = [
    "text/plain;charset=utf-8",
    "text/plain",
    "UTF8_STRING",
    "TEXT",
    "STRING",
];

/// `text` on the clipboard, kept there until something else is copied. False where this
/// desktop offers no way to set it without a focused window.
pub fn set_text(text: String) -> bool {
    if !offered() {
        return false;
    }
    std::thread::Builder::new()
        .name("clipboard source".into())
        .spawn(move || {
            if !ext::serve(&text) {
                wlr::serve(&text);
            }
        })
        .is_ok()
}

/// Whether this session's compositor offers either version, asked once.
pub fn offered() -> bool {
    static OFFERED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFFERED.get_or_init(|| {
        std::env::var_os("WAYLAND_DISPLAY").is_some() && (ext::offered() || wlr::offered())
    })
}

/// One version of the protocol: its four interfaces, the same in both but for their names.
macro_rules! data_control {
    ($family:ident, $version:literal, $($proto:ident)::+, $mgr:ident :: $Mgr:ident, $dev:ident :: $Dev:ident,
     $off:ident :: $Off:ident, $src:ident :: $Src:ident) => {
        mod $family {
            use super::TEXT;
            use wayland_client::globals::{registry_queue_init, GlobalListContents};
            use wayland_client::protocol::{wl_registry::WlRegistry, wl_seat::WlSeat};
            use wayland_client::{
                delegate_noop, event_created_child, Connection, Dispatch, EventQueue, QueueHandle,
            };
            use $($proto)::+::{$dev::{self, $Dev}, $mgr::$Mgr, $off::$Off, $src::{self, $Src}};

            /// The seat's clipboard device, on a connection of its own.
            fn open<S>() -> Option<(Connection, EventQueue<S>, $Mgr, $Dev)>
            where
                S: Dispatch<WlRegistry, GlobalListContents>
                    + Dispatch<WlSeat, ()>
                    + Dispatch<$Mgr, ()>
                    + Dispatch<$Dev, ()>
                    + 'static,
            {
                let conn = Connection::connect_to_env().ok()?;
                let (globals, queue) = registry_queue_init::<S>(&conn).ok()?;
                let qh = queue.handle();
                let manager: $Mgr = globals.bind(&qh, 1..=$version, ()).ok()?;
                let seat: WlSeat = globals.bind(&qh, 1..=7, ()).ok()?;
                let device = manager.get_data_device(&seat, &qh, ());
                Some((conn, queue, manager, device))
            }

            pub(super) fn offered() -> bool {
                open::<Serve>().is_some()
            }

            /// Serving one text as the clipboard until something else is copied.
            pub(super) struct Serve {
                text: Vec<u8>,
                replaced: bool,
            }

            pub(super) fn serve(text: &str) -> bool {
                let Some((_conn, mut queue, manager, device)) = open::<Serve>() else {
                    return false;
                };
                let mut state = Serve {
                    text: text.as_bytes().to_vec(),
                    replaced: false,
                };
                let source = manager.create_data_source(&queue.handle(), ());
                for mime in TEXT {
                    source.offer(mime.to_string());
                }
                device.set_selection(Some(&source));
                while !state.replaced && queue.blocking_dispatch(&mut state).is_ok() {}
                source.destroy();
                device.destroy();
                true
            }

            impl Dispatch<$Src, ()> for Serve {
                fn event(
                    state: &mut Self,
                    _: &$Src,
                    event: $src::Event,
                    _: &(),
                    _: &Connection,
                    _: &QueueHandle<Self>,
                ) {
                    match event {
                        // Written off this thread: an app that never reads would otherwise hold it,
                        // and with it the news that the copy was replaced.
                        $src::Event::Send { fd, .. } => {
                            use std::io::Write as _;
                            let text = state.text.clone();
                            let _ = std::thread::Builder::new()
                                .name("clipboard send".into())
                                .spawn(move || {
                                    let _ = std::fs::File::from(fd).write_all(&text);
                                });
                        }
                        $src::Event::Cancelled => state.replaced = true,
                        _ => {}
                    }
                }
            }

            impl Dispatch<$Dev, ()> for Serve {
                fn event(
                    state: &mut Self,
                    _: &$Dev,
                    event: $dev::Event,
                    _: &(),
                    _: &Connection,
                    _: &QueueHandle<Self>,
                ) {
                    // Offers of what others copy are not wanted here.
                    match event {
                        $dev::Event::Selection { id: Some(o) }
                        | $dev::Event::PrimarySelection { id: Some(o) } => o.destroy(),
                        $dev::Event::Finished => state.replaced = true,
                        _ => {}
                    }
                }
                event_created_child!(Serve, $Dev, [$dev::EVT_DATA_OFFER_OPCODE => ($Off, ())]);
            }

            impl Dispatch<WlRegistry, GlobalListContents> for Serve {
                fn event(
                    _: &mut Self,
                    _: &WlRegistry,
                    _: wayland_client::protocol::wl_registry::Event,
                    _: &GlobalListContents,
                    _: &Connection,
                    _: &QueueHandle<Self>,
                ) {
                }
            }
            delegate_noop!(Serve: ignore WlSeat);
            delegate_noop!(Serve: $Mgr);
            delegate_noop!(Serve: ignore $Off);
        }
    };
}

data_control!(
    ext,
    1,
    wayland_protocols::ext::data_control::v1::client,
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_device_v1::ExtDataControlDeviceV1,
    ext_data_control_offer_v1::ExtDataControlOfferV1,
    ext_data_control_source_v1::ExtDataControlSourceV1
);
data_control!(
    wlr,
    2,
    wayland_protocols_wlr::data_control::v1::client,
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_device_v1::ZwlrDataControlDeviceV1,
    zwlr_data_control_offer_v1::ZwlrDataControlOfferV1,
    zwlr_data_control_source_v1::ZwlrDataControlSourceV1
);
