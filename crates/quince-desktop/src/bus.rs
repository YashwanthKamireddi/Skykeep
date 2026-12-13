//! The session and system D-Bus, one connection each for the whole run.
//!
//! Every read of a desktop setting, the tray's host check and every watcher (UPower, the
//! network, logind, the Settings portal) used to open a connection of its own: a socket, an
//! authentication and a `Hello` each time a window was focused, and ten connections held at
//! once. They now share these two, made the first time one is asked for. A connection is
//! cheap to clone, and any number of proxies and signal streams can run over one.
//!
//! What serves objects under a name of its own keeps its own connection: the tray (ksni), the
//! widgets' bus (today_bus.rs), the desktop's search (search_provider.rs) and the notification
//! listener (notices.rs).

use std::time::Duration;

static SESSION: tokio::sync::OnceCell<zbus::Connection> = tokio::sync::OnceCell::const_new();
static SYSTEM: tokio::sync::OnceCell<zbus::Connection> = tokio::sync::OnceCell::const_new();
static PORTAL: tokio::sync::OnceCell<zbus::Proxy<'static>> = tokio::sync::OnceCell::const_new();

/// The session bus, or `None` where there is none. A failure is not kept: a bus that comes up
/// later (a session started after Skykeep) is found the next time.
pub async fn session() -> Option<zbus::Connection> {
    SESSION
        .get_or_try_init(zbus::Connection::session)
        .await
        .ok()
        .cloned()
}

/// The system bus, or `None` where there is none (a container, a minimal install).
pub async fn system() -> Option<zbus::Connection> {
    SYSTEM
        .get_or_try_init(zbus::Connection::system)
        .await
        .ok()
        .cloned()
}

/// A method call on the shared session bus from a thread outside the async runtime, given up
/// after `limit`. The shared connection has no limit of its own, as a portal started on demand
/// can rightly take a few seconds; a check made on the main thread cannot wait that long.
pub fn call_blocking<B>(
    destination: &str,
    path: &str,
    interface: &str,
    method: &str,
    body: &B,
    limit: Duration,
) -> Option<zbus::Result<zbus::Message>>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    async_io::block_on(async {
        let bus = session().await?;
        let call = bus.call_method(Some(destination), path, Some(interface), method, body);
        let late = async {
            async_io::Timer::after(limit).await;
        };
        futures_util::pin_mut!(call, late);
        match futures_util::future::select(call, late).await {
            futures_util::future::Either::Left((reply, _)) => Some(reply),
            futures_util::future::Either::Right(_) => Some(Err(zbus::Error::InputOutput(
                std::sync::Arc::new(std::io::ErrorKind::TimedOut.into()),
            ))),
        }
    })
}

/// The desktop's Settings portal, where the appearance (appearance.rs) and GNOME's clock
/// (hour_cycle.rs) are read and followed. Properties are not cached: it has none worth keeping,
/// and every value is asked for with `ReadOne`.
pub async fn settings_portal() -> Option<zbus::Proxy<'static>> {
    PORTAL
        .get_or_try_init(|| async {
            let bus = session().await.ok_or(zbus::Error::Unsupported)?;
            zbus::proxy::Builder::<zbus::Proxy<'static>>::new(&bus)
                .destination("org.freedesktop.portal.Desktop")?
                .path("/org/freedesktop/portal/desktop")?
                .interface("org.freedesktop.portal.Settings")?
                .cache_properties(zbus::proxy::CacheProperties::No)
                .build()
                .await
        })
        .await
        .ok()
        .cloned()
}
