//! The private channel between `skykeep mcp` and the running app: only this user's programs on
//! this computer can open it, and nothing reaches it over a network.
//!
//! - Linux: a Unix socket in the user's runtime folder (`$XDG_RUNTIME_DIR`, which only the user
//!   can enter), in a folder of its own made 0700, the socket itself 0600; and every program that
//!   connects is asked of the kernel who it runs as (`SO_PEERCRED`) and turned away unless it is
//!   this user. In a Flatpak the runtime folder is the app's own shared one, so `skykeep mcp`
//!   started by `flatpak run` reaches the app the same way.
//! - Windows: a named pipe in this session whose security descriptor lets this user and no one
//!   else open it (not even the system, not a low-integrity process), with remote clients
//!   refused.
//!
//! Who connects is this user; which connection they are is proven by the key the AI app was
//! set up with, checked by the broker.

use std::io;
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;
use tokio::io::{AsyncRead, AsyncWrite};

/// Either end of the channel, whatever carries it.
pub trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

/// A boxed end of the channel.
pub type Stream = Box<dyn Io>;

/// Where the channel is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    #[cfg(unix)]
    path: PathBuf,
    #[cfg(windows)]
    name: String,
}

impl Endpoint {
    /// The app's channel, for its identifier (tauri.conf.json's `identifier`). On Linux in the
    /// runtime folder; without one (no login session set it), in `fallback`, a folder only
    /// this user can enter (the library's own).
    #[must_use]
    pub fn for_app(identifier: &str, fallback: Option<&Path>) -> Option<Self> {
        #[cfg(unix)]
        {
            let runtime = std::env::var_os("XDG_RUNTIME_DIR")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute());
            // A Flatpak's own runtime folder is private to each instance but for `app/<id>`,
            // which every instance of the app shares.
            let dir = match (runtime, std::env::var("FLATPAK_ID").ok()) {
                (Some(rt), Some(id)) => rt.join("app").join(id).join("connections"),
                (Some(rt), None) => rt.join(identifier).join("connections"),
                (None, _) => fallback?.join("connections"),
            };
            Some(Self::at(dir.join("channel.sock")))
        }
        #[cfg(windows)]
        {
            let _ = fallback;
            let session = this_session()?;
            Some(Self {
                name: format!(r"\\.\pipe\{identifier}.connections.{session}"),
            })
        }
    }

    /// A channel at `path` (a socket's), for tests.
    #[cfg(unix)]
    #[must_use]
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    /// A pipe called `name`, for tests.
    #[cfg(windows)]
    #[must_use]
    pub fn named(name: String) -> Self {
        Self { name }
    }
}

/// Open the channel, as `skykeep mcp` does. An error when nothing is listening.
pub async fn connect(endpoint: &Endpoint) -> io::Result<Stream> {
    #[cfg(unix)]
    {
        let stream = tokio::net::UnixStream::connect(&endpoint.path).await?;
        // The key is said next: only to a listener that runs as this user, never to one
        // another user put in the path.
        let ours = stream.peer_cred().is_ok_and(|c| c.uid() == this_user());
        if !ours {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the channel is held by someone else",
            ));
        }
        Ok(Box::new(stream))
    }
    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ClientOptions;
        // ERROR_PIPE_BUSY: every instance is taken this moment; the server makes the next at
        // once, so a short wait finds it.
        const PIPE_BUSY: i32 = 231;
        for _ in 0..50 {
            match ClientOptions::new().open(&endpoint.name) {
                Ok(pipe) => {
                    // The key is said next: only to a pipe this user's own process serves,
                    // never to one someone else made first under the same name.
                    if !server_is_this_user(&pipe) {
                        return Err(io::Error::new(
                            io::ErrorKind::PermissionDenied,
                            "the channel is held by someone else",
                        ));
                    }
                    return Ok(Box::new(pipe));
                }
                Err(e) if e.raw_os_error() == Some(PIPE_BUSY) => {
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "the channel stayed busy",
        ))
    }
}

/// The app's end: takes connections from this user's programs only.
pub struct Listener {
    #[cfg(unix)]
    inner: tokio::net::UnixListener,
    #[cfg(unix)]
    path: PathBuf,
    #[cfg(windows)]
    name: String,
    #[cfg(windows)]
    next: Option<tokio::net::windows::named_pipe::NamedPipeServer>,
}

impl Listener {
    /// Listen at `endpoint`. Another copy of the app already listening is an error
    /// (`AddrInUse`), never a channel taken from it; one left by an app that ended is replaced.
    ///
    /// Async for where it is called, not for anything it waits for: the socket needs the runtime
    /// around it. Called from the main thread as Skykeep started, it ended Skykeep: an AI app
    /// that found it closed and started it never got an answer.
    #[allow(clippy::unused_async)]
    pub async fn bind(endpoint: &Endpoint) -> io::Result<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
            let dir = endpoint
                .path
                .parent()
                .ok_or_else(|| io::Error::other("the channel has no folder"))?;
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)?;
            // Made earlier with other permissions, or by someone else: not used.
            let meta = std::fs::symlink_metadata(dir)?;
            if !meta.is_dir() || owner(&meta) != this_user() {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "the channel's folder belongs to someone else",
                ));
            }
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
            if endpoint.path.exists() {
                // Someone answers there: another Skykeep. Nobody: left by one that ended.
                if std::os::unix::net::UnixStream::connect(&endpoint.path).is_ok() {
                    return Err(io::Error::new(
                        io::ErrorKind::AddrInUse,
                        "another Skykeep is already answering",
                    ));
                }
                std::fs::remove_file(&endpoint.path)?;
            }
            let inner = tokio::net::UnixListener::bind(&endpoint.path)?;
            std::fs::set_permissions(&endpoint.path, std::fs::Permissions::from_mode(0o600))?;
            Ok(Self {
                inner,
                path: endpoint.path.clone(),
            })
        }
        #[cfg(windows)]
        {
            let next = Some(make_pipe(&endpoint.name, true)?);
            Ok(Self {
                name: endpoint.name.clone(),
                next,
            })
        }
    }

    /// The next program to connect that runs as this user. Anyone else is turned away before
    /// a byte is read.
    pub async fn accept(&mut self) -> io::Result<Stream> {
        #[cfg(unix)]
        loop {
            let (stream, _) = self.inner.accept().await?;
            match stream.peer_cred() {
                Ok(cred) if cred.uid() == this_user() => return Ok(Box::new(stream)),
                _ => drop(stream),
            }
        }
        #[cfg(windows)]
        {
            let pipe = match self.next.take() {
                Some(pipe) => pipe,
                None => make_pipe(&self.name, false)?,
            };
            pipe.connect().await?;
            // The next instance before this one is handed on, so a second program connecting
            // finds the pipe there.
            self.next = Some(make_pipe(&self.name, false)?);
            Ok(Box::new(pipe))
        }
    }
}

#[cfg(unix)]
impl Drop for Listener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(unix)]
fn this_user() -> u32 {
    // SAFETY: geteuid has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

#[cfg(unix)]
fn owner(meta: &std::fs::Metadata) -> u32 {
    use std::os::unix::fs::MetadataExt;
    meta.uid()
}

#[cfg(windows)]
fn make_pipe(
    name: &str,
    first: bool,
) -> io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {
    use tokio::net::windows::named_pipe::ServerOptions;
    let mut security = PipeSecurity::this_user_only()
        .ok_or_else(|| io::Error::other("the pipe's security could not be made"))?;
    // SAFETY: the security attributes live until the pipe is made, in this statement.
    unsafe {
        ServerOptions::new()
            // The first instance must be new: a pipe of this name someone else made first is
            // never answered on.
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(name, security.as_raw())
    }
}

/// A security descriptor that lets this user, and nobody else, open the pipe. Unlike the
/// thumbnail pipe's (quince-thumbs), no low-integrity label: a sandboxed process (a browser's
/// renderer) has no business here, and the default label keeps it out.
#[cfg(windows)]
struct PipeSecurity {
    descriptor: windows::Win32::Security::PSECURITY_DESCRIPTOR,
    attributes: windows::Win32::Security::SECURITY_ATTRIBUTES,
}

#[cfg(windows)]
impl PipeSecurity {
    fn this_user_only() -> Option<Self> {
        use windows::Win32::Security::Authorization::{
            ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        };
        use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
        let user = this_user_sid()?;
        // Full access for this user only; `P`: nothing inherited from anywhere.
        let sddl = format!("D:P(A;;GA;;;{user})");
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: a string alive for the call; the descriptor is ours, freed in `drop`.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &windows_core::HSTRING::from(sddl),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
        }
        .ok()?;
        Some(Self {
            descriptor,
            attributes: SECURITY_ATTRIBUTES {
                nLength: u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>()).ok()?,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: false.into(),
            },
        })
    }

    fn as_raw(&mut self) -> *mut std::ffi::c_void {
        std::ptr::addr_of_mut!(self.attributes).cast()
    }
}

#[cfg(windows)]
impl Drop for PipeSecurity {
    fn drop(&mut self) {
        use windows::Win32::Foundation::{LocalFree, HLOCAL};
        // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW, freed once.
        unsafe { LocalFree(Some(HLOCAL(self.descriptor.0))) };
    }
}

/// Whether the process serving `pipe` runs as this user.
#[cfg(windows)]
fn server_is_this_user(pipe: &tokio::net::windows::named_pipe::NamedPipeClient) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut pid = 0u32;
    // SAFETY: the pipe's handle, alive for the call; an out value on the stack.
    if unsafe { GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &mut pid) }.is_err() {
        return false;
    }
    // SAFETY: a process handle for reading its token only, closed below.
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        return false;
    };
    let theirs = user_sid_of(process);
    // SAFETY: opened above, closed once.
    unsafe {
        let _ = CloseHandle(process);
    }
    theirs.is_some() && theirs == this_user_sid()
}

/// This process's user, as a SID string (`S-1-5-21-…`).
#[cfg(windows)]
fn this_user_sid() -> Option<String> {
    use windows::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: the pseudo-handle of this process, valid always.
    user_sid_of(unsafe { GetCurrentProcess() })
}

/// The user a process runs as, as a SID string.
#[cfg(windows)]
fn user_sid_of(process: windows::Win32::Foundation::HANDLE) -> Option<String> {
    use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL};
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    use windows::Win32::System::Threading::OpenProcessToken;
    let mut token = HANDLE::default();
    // SAFETY: a process handle the caller holds; the token is closed below.
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.ok()?;
    let mut needed = 0u32;
    // SAFETY: asked for its size first, then read into a buffer of that size.
    unsafe {
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut needed);
        let mut buffer = vec![0u64; (needed as usize).div_ceil(8)];
        let read = GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            needed,
            &mut needed,
        );
        let _ = CloseHandle(token);
        read.ok()?;
        let sid = (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let mut text = windows_core::PWSTR::null();
        ConvertSidToStringSidW(sid, &mut text).ok()?;
        let user = text.to_string().ok();
        LocalFree(Some(HLOCAL(text.0.cast())));
        user
    }
}

/// This process's Windows session: the pipe is one per signed-in session.
#[cfg(windows)]
fn this_session() -> Option<u32> {
    use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    use windows::Win32::System::Threading::GetCurrentProcessId;
    let mut session = 0u32;
    // SAFETY: our own process id and an out value on the stack.
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) }.ok()?;
    Some(session)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// The socket is this user's alone (0600, in a 0700 folder); this user's program gets
    /// through; a second listener on the same channel is refused, never given it; one left by
    /// an app that ended is replaced.
    #[tokio::test]
    async fn the_channel_is_this_users_alone() {
        let dir = tempfile::tempdir().unwrap();
        let endpoint = Endpoint::at(dir.path().join("connections/channel.sock"));
        let mut listener = Listener::bind(&endpoint).await.unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir.path().join("connections/channel.sock")), 0o600);
        assert_eq!(mode(&dir.path().join("connections")), 0o700);

        let accepted = tokio::spawn(async move {
            let mut s = listener.accept().await.unwrap();
            let mut b = [0u8; 2];
            s.read_exact(&mut b).await.unwrap();
            (listener, b)
        });
        let mut c = connect(&endpoint).await.unwrap();
        c.write_all(b"hi").await.unwrap();
        let (listener, got) = accepted.await.unwrap();
        assert_eq!(&got, b"hi");

        let second = Listener::bind(&endpoint).await.err().unwrap();
        assert_eq!(second.kind(), io::ErrorKind::AddrInUse);

        // Ended without cleaning up (a crash): the socket file stays, and nobody answers.
        drop(listener);
        let path = dir.path().join("connections/channel.sock");
        drop(std::os::unix::net::UnixListener::bind(&path).unwrap());
        assert!(path.exists());
        Listener::bind(&endpoint)
            .await
            .expect("a stale socket is replaced");
    }

    /// A folder for the channel made earlier with other permissions is made private again.
    #[tokio::test]
    async fn a_folder_with_other_permissions_is_made_private() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("connections");
        std::fs::create_dir(&folder).unwrap();
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o777)).unwrap();
        let _l = Listener::bind(&Endpoint::at(folder.join("channel.sock")))
            .await
            .unwrap();
        assert_eq!(
            std::fs::metadata(&folder).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
}
