//! Signing in with a security key (FIDO2): the key is asked to sign Apple's challenge, as a
//! browser asks it on icloud.com (issue #591).
//!
//! Linux only, and spoken to directly: the key is a `/dev/hidraw*` device, and the two
//! protocols on top of it — CTAPHID framing and CTAP2's `authenticatorGetAssertion` in CBOR —
//! are small enough to write here, so no HID library (and no C library under it) is built into
//! every package. Systemd's `60-fido-id.rules` gives the signed-in person access to a FIDO key;
//! a sandbox (Flatpak without `--device=all`, Snap without `u2f-devices`) hides it.
//!
//! The answer is what pyicloud sends (`confirm_security_key`): the client data names
//! `https://apple.com` as its origin, the challenge and key handles come base64url, and what is
//! sent back is plain base64.

use base64::engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64URL};
use base64::Engine;
use sha2::{Digest, Sha256};

/// What Apple asked the key to sign (`fsaChallenge`).
#[derive(Clone, Debug)]
pub struct Request {
    pub challenge: String,
    pub rp_id: String,
    pub key_handles: Vec<String>,
}

/// The key's answer, as Apple's `verify/security/key` takes it.
#[derive(Debug)]
pub struct Assertion {
    pub client_data: Vec<u8>,
    pub authenticator_data: Vec<u8>,
    pub signature: Vec<u8>,
    pub credential_id: Vec<u8>,
    pub user_handle: Option<Vec<u8>>,
}

impl Assertion {
    pub fn payload(&self, req: &Request) -> serde_json::Value {
        serde_json::json!({
            "challenge": req.challenge,
            "clientData": B64.encode(&self.client_data),
            "signatureData": B64.encode(&self.signature),
            "authenticatorData": B64.encode(&self.authenticator_data),
            "userHandle": self.user_handle.as_ref().map(|h| B64.encode(h)),
            "credentialID": B64.encode(&self.credential_id),
            "rpId": req.rp_id,
        })
    }
}

/// Apple's base64url, padded or not; the standard alphabet read too, as pyicloud reads it.
fn unb64(s: &str) -> Result<Vec<u8>, String> {
    let s: String = s
        .trim()
        .trim_end_matches('=')
        .chars()
        .map(|c| match c {
            '+' => '-',
            '/' => '_',
            c => c,
        })
        .collect();
    B64URL
        .decode(s)
        .map_err(|_| "Apple sent a security-key challenge Skykeep can't read.".to_string())
}

/// The client data a browser would make for this challenge, in a browser's order.
fn client_data(challenge: &[u8]) -> Vec<u8> {
    format!(
        r#"{{"type":"webauthn.get","challenge":"{}","origin":"https://apple.com","crossOrigin":false}}"#,
        B64URL.encode(challenge)
    )
    .into_bytes()
}

/// Ask the security key to sign Apple's challenge. Blocks until the key is touched, the key
/// gives up (about thirty seconds), [`WAIT`] runs out, or [`cancel`] is called: run it off the
/// async runtime.
pub fn assert(req: &Request) -> Result<Assertion, String> {
    let challenge = unb64(&req.challenge)?;
    let handles = req
        .key_handles
        .iter()
        .map(|h| unb64(h))
        .collect::<Result<Vec<_>, _>>()?;
    let client_data = client_data(&challenge);
    let cbor = get_assertion_request(&req.rp_id, &Sha256::digest(&client_data), &handles);
    CANCEL.store(false, std::sync::atomic::Ordering::SeqCst);
    let reply = hid::transact(&cbor)?;
    let mut a = parse_assertion(&reply)?;
    // The key may leave the credential out when it was offered only one.
    if a.credential_id.is_empty() {
        a.credential_id = handles.into_iter().next().unwrap_or_default();
    }
    a.client_data = client_data;
    Ok(a)
}

// --- CBOR, as much of it as getAssertion needs -------------------------------------------------

fn head(out: &mut Vec<u8>, major: u8, len: usize) {
    let m = major << 5;
    match len {
        0..24 => out.push(m | len as u8),
        24..256 => out.extend([m | 24, len as u8]),
        _ => {
            out.push(m | 25);
            out.extend((len as u16).to_be_bytes());
        }
    }
}

fn text(out: &mut Vec<u8>, s: &str) {
    head(out, 3, s.len());
    out.extend(s.as_bytes());
}

fn bytes(out: &mut Vec<u8>, b: &[u8]) {
    head(out, 2, b.len());
    out.extend(b);
}

/// `authenticatorGetAssertion` (0x02): rpId, clientDataHash, allowList. Options left out: user
/// presence is asked by default, and user verification (a PIN) is not asked, as Apple asks.
fn get_assertion_request(rp_id: &str, hash: &[u8], handles: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0x02];
    head(&mut out, 5, 3);
    head(&mut out, 0, 1);
    text(&mut out, rp_id);
    head(&mut out, 0, 2);
    bytes(&mut out, hash);
    head(&mut out, 0, 3);
    head(&mut out, 4, handles.len());
    for h in handles {
        head(&mut out, 5, 2);
        text(&mut out, "id");
        bytes(&mut out, h);
        text(&mut out, "type");
        text(&mut out, "public-key");
    }
    out
}

#[derive(Debug, PartialEq)]
enum Cbor {
    Int(i128),
    Bytes(Vec<u8>),
    Text(String),
    Array(Vec<Cbor>),
    Map(Vec<(Cbor, Cbor)>),
    Simple(u8),
}

impl Cbor {
    fn get(&self, key: &Cbor) -> Option<&Cbor> {
        match self {
            Cbor::Map(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn bytes(&self) -> Option<Vec<u8>> {
        match self {
            Cbor::Bytes(b) => Some(b.clone()),
            _ => None,
        }
    }
}

/// How deep a key's answer may nest: getAssertion's is three deep. A device answering deeper
/// is refused rather than followed down until the thread's stack runs out.
const DEPTH: usize = 16;

fn decode(b: &mut &[u8]) -> Option<Cbor> {
    decode_at(b, 0)
}

fn decode_at(b: &mut &[u8], depth: usize) -> Option<Cbor> {
    if depth > DEPTH {
        return None;
    }
    let (&first, rest) = b.split_first()?;
    *b = rest;
    let major = first >> 5;
    let n = match first & 0x1f {
        n @ 0..24 => u64::from(n),
        24..=27 => {
            let size = 1 << ((first & 0x1f) - 24);
            let (num, rest) = b.split_at_checked(size)?;
            *b = rest;
            num.iter().fold(0, |acc, &x| acc << 8 | u64::from(x))
        }
        _ => return None,
    };
    let mut take = |len: u64| -> Option<Vec<u8>> {
        let (v, rest) = b.split_at_checked(usize::try_from(len).ok()?)?;
        *b = rest;
        Some(v.to_vec())
    };
    Some(match major {
        0 => Cbor::Int(i128::from(n)),
        1 => Cbor::Int(-1 - i128::from(n)),
        2 => Cbor::Bytes(take(n)?),
        3 => Cbor::Text(String::from_utf8(take(n)?).ok()?),
        4 => Cbor::Array(
            (0..n)
                .map(|_| decode_at(b, depth + 1))
                .collect::<Option<_>>()?,
        ),
        5 => Cbor::Map(
            (0..n)
                .map(|_| Some((decode_at(b, depth + 1)?, decode_at(b, depth + 1)?)))
                .collect::<Option<_>>()?,
        ),
        // Tags read as what they tag.
        6 => decode_at(b, depth + 1)?,
        _ => Cbor::Simple(u8::try_from(n).ok()?),
    })
}

/// The status byte, then the response map: 1 credential, 2 authData, 3 signature, 4 user.
fn parse_assertion(reply: &[u8]) -> Result<Assertion, String> {
    let (&status, mut body) = reply
        .split_first()
        .ok_or("The security key said nothing.")?;
    if status != 0 {
        return Err(ctap_words(status));
    }
    let map = decode(&mut body).ok_or("The security key's answer couldn't be read.")?;
    let field = |k: i128| map.get(&Cbor::Int(k));
    let id = Cbor::Text("id".into());
    Ok(Assertion {
        client_data: Vec::new(),
        credential_id: field(1)
            .and_then(|c| c.get(&id))
            .and_then(Cbor::bytes)
            .unwrap_or_default(),
        authenticator_data: field(2)
            .and_then(Cbor::bytes)
            .ok_or("The security key's answer had no authenticator data.")?,
        signature: field(3)
            .and_then(Cbor::bytes)
            .ok_or("The security key's answer had no signature.")?,
        user_handle: field(4).and_then(|u| u.get(&id)).and_then(Cbor::bytes),
    })
}

/// What a CTAP2 error means for the person holding the key.
fn ctap_words(status: u8) -> String {
    match status {
        0x2E => "This security key isn't one added to this Apple Account. Try another key.".into(),
        0x27 | 0x2F | 0x3A => {
            "The security key wasn't touched in time. Try again, and touch it when it flashes."
                .into()
        }
        0x31 | 0x32 | 0x34 | 0x35 | 0x36 => {
            "This security key asks for its PIN, which Skykeep can't ask for yet.".into()
        }
        s => format!("The security key refused (CTAP error 0x{s:02X}). Try again."),
    }
}

#[cfg(target_os = "linux")]
mod hid {
    //! CTAPHID over Linux's hidraw: 64-byte reports, the first carrying a command and length,
    //! the rest a sequence number.
    use std::fs::{self, File, OpenOptions};
    use std::io::{Read, Write};
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    const REPORT: usize = 64;
    const BROADCAST: [u8; 4] = [0xff; 4];
    const INIT: u8 = 0x86;
    const CBOR: u8 = 0x90;
    const KEEPALIVE: u8 = 0xBB;
    const CANCEL: u8 = 0x11;
    const ERROR: u8 = 0xBF;

    /// The first hidraw device whose report descriptor names the FIDO usage page (0xF1D0).
    // ponytail: first key found; with several plugged in, the others are not asked.
    fn open_key() -> Result<File, String> {
        let none = || "No security key found. Plug it in, then try again.".to_string();
        let mut names: Vec<_> = fs::read_dir("/sys/class/hidraw")
            .map_err(|_| none())?
            .flatten()
            .map(|e| e.file_name())
            .collect();
        names.sort();
        for name in names {
            let desc = fs::read(format!(
                "/sys/class/hidraw/{}/device/report_descriptor",
                name.to_string_lossy()
            ))
            .unwrap_or_default();
            if desc.windows(3).any(|w| w == [0x06, 0xD0, 0xF1]) {
                // Not blocking: a read waits in `next` with a deadline, never for good.
                return OpenOptions::new()
                    .read(true)
                    .write(true)
                    .custom_flags(libc::O_NONBLOCK)
                    .open(format!("/dev/{}", name.to_string_lossy()))
                    .map_err(|_| {
                        "Skykeep isn't allowed to use the security key. If Skykeep runs in a \
                         sandbox (Flatpak, Snap), it can't reach the key from there."
                            .to_string()
                    });
            }
        }
        Err(none())
    }

    fn lost(_: std::io::Error) -> String {
        "The security key stopped answering. Plug it in again, then try again.".into()
    }

    fn send(f: &mut File, cid: [u8; 4], cmd: u8, data: &[u8]) -> Result<(), String> {
        let len = u16::try_from(data.len()).map_err(|_| "Too much for the security key.")?;
        let mut chunks = data.chunks(REPORT - 7);
        let first = chunks.next().unwrap_or_default();
        // Report id 0, then the report.
        let mut pkt = vec![0u8; REPORT + 1];
        pkt[1..5].copy_from_slice(&cid);
        pkt[5] = cmd;
        pkt[6..8].copy_from_slice(&len.to_be_bytes());
        pkt[8..8 + first.len()].copy_from_slice(first);
        f.write_all(&pkt).map_err(lost)?;
        for (seq, chunk) in data[first.len()..].chunks(REPORT - 5).enumerate() {
            let mut pkt = vec![0u8; REPORT + 1];
            pkt[1..5].copy_from_slice(&cid);
            pkt[5] = seq as u8;
            pkt[6..6 + chunk.len()].copy_from_slice(chunk);
            f.write_all(&pkt).map_err(lost)?;
        }
        Ok(())
    }

    /// The next report from the key, waiting at most until `until`, and giving up (and telling
    /// the key to stop) once [`super::cancel`] is called.
    fn next(
        f: &mut File,
        cid: [u8; 4],
        pkt: &mut [u8; REPORT],
        until: Instant,
    ) -> Result<(), String> {
        loop {
            if super::CANCEL.load(Ordering::SeqCst) {
                if cid != BROADCAST {
                    let _ = send(f, cid, CANCEL, &[]);
                }
                return Err("Cancelled.".into());
            }
            match f.read(pkt) {
                Ok(n) if n == REPORT => return Ok(()),
                Ok(_) => return Err(lost(std::io::ErrorKind::UnexpectedEof.into())),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(lost(e)),
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                if cid != BROADCAST {
                    let _ = send(f, cid, CANCEL, &[]);
                }
                return Err(
                    "The security key wasn't touched in time. Select Continue to try again.".into(),
                );
            }
            // Woken by the key's next report, or after a fifth of a second to look at Cancel.
            let mut fd = libc::pollfd {
                fd: f.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            let slice = left.min(Duration::from_millis(200));
            let ms = libc::c_int::try_from(slice.as_millis()).unwrap_or(200);
            // SAFETY: one pollfd, alive for the call.
            unsafe { libc::poll(&raw mut fd, 1, ms) };
        }
    }

    /// The answer to `cmd` on `cid`, waiting out keepalives (the key waiting for a touch), for
    /// no longer than [`super::WAIT`].
    fn receive(f: &mut File, cid: [u8; 4], cmd: u8) -> Result<Vec<u8>, String> {
        let until = Instant::now() + super::WAIT;
        let mut pkt = [0u8; REPORT];
        let (len, mut data) = loop {
            next(f, cid, &mut pkt, until)?;
            if pkt[..4] != cid || pkt[4] == KEEPALIVE {
                continue;
            }
            if pkt[4] == ERROR {
                return Err(format!(
                    "The security key refused (CTAPHID error 0x{:02X}). Try again.",
                    pkt[7]
                ));
            }
            if pkt[4] != cmd {
                return Err("The security key answered something else.".into());
            }
            let len = usize::from(u16::from_be_bytes([pkt[5], pkt[6]]));
            break (len, pkt[7..].to_vec());
        };
        while data.len() < len {
            next(f, cid, &mut pkt, until)?;
            if pkt[..4] == cid {
                data.extend_from_slice(&pkt[5..]);
            }
        }
        data.truncate(len);
        Ok(data)
    }

    /// Open a channel to the key, send one CTAP2 request, return the key's answer.
    pub fn transact(cbor: &[u8]) -> Result<Vec<u8>, String> {
        let mut f = open_key()?;
        let nonce: [u8; 8] = rand::random();
        send(&mut f, BROADCAST, INIT, &nonce)?;
        let cid = loop {
            let r = receive(&mut f, BROADCAST, INIT)?;
            // Another program's INIT answer, on the shared broadcast channel, is not ours.
            if r.len() >= 12 && r[..8] == nonce {
                break [r[8], r[9], r[10], r[11]];
            }
        };
        send(&mut f, cid, CBOR, cbor)?;
        receive(&mut f, cid, CBOR)
    }
}

#[cfg(not(target_os = "linux"))]
mod hid {
    pub fn transact(_: &[u8]) -> Result<Vec<u8>, String> {
        Err("Skykeep can't use security keys on this system yet.".into())
    }
}

/// Set by [`cancel`]; the wait for a touch looks at it between short waits.
static CANCEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The longest wait for a touch: a little past the key's own (about thirty seconds), so a key
/// that never answers can't leave the sign-in waiting for good.
pub const WAIT: std::time::Duration = std::time::Duration::from_secs(35);

/// The wait for a touch given up: the key is told to stop (CTAPHID_CANCEL), and [`assert`]
/// returns.
pub fn cancel() {
    CANCEL.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// Whether this build can talk to a security key at all.
pub const SUPPORTED: bool = cfg!(target_os = "linux");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_is_ctap2_canonical_cbor() {
        let req = get_assertion_request("apple.com", &[7; 32], &[vec![1, 2, 3]]);
        let mut want = vec![0x02, 0xA3, 0x01, 0x69];
        want.extend(b"apple.com");
        want.extend([0x02, 0x58, 0x20]);
        want.extend([7; 32]);
        want.extend([0x03, 0x81, 0xA2, 0x62]);
        want.extend(b"id");
        want.extend([0x43, 1, 2, 3, 0x64]);
        want.extend(b"type");
        want.push(0x6A);
        want.extend(b"public-key");
        assert_eq!(req, want);
        // And it reads back.
        assert!(decode(&mut &req[1..]).is_some());
    }

    #[test]
    fn an_answer_is_read_and_an_error_is_said() {
        let mut reply = vec![0x00, 0xA4, 0x01, 0xA2, 0x62];
        reply.extend(b"id");
        reply.extend([0x42, 9, 9, 0x64]);
        reply.extend(b"type");
        reply.push(0x6A);
        reply.extend(b"public-key");
        reply.extend([0x02, 0x43, 1, 2, 3, 0x03, 0x42, 4, 5, 0x04, 0xA1, 0x62]);
        reply.extend(b"id");
        reply.extend([0x41, 6]);
        let a = parse_assertion(&reply).unwrap();
        assert_eq!(a.credential_id, [9, 9]);
        assert_eq!(a.authenticator_data, [1, 2, 3]);
        assert_eq!(a.signature, [4, 5]);
        assert_eq!(a.user_handle, Some(vec![6]));

        assert!(parse_assertion(&[0x2E])
            .unwrap_err()
            .contains("isn't one added"));
    }

    #[test]
    fn an_answer_nested_past_any_assertion_is_refused() {
        // A device answering arrays inside arrays, 100 deep: refused, not followed down.
        let mut deep = vec![0x81u8; 100];
        deep.push(0x00);
        assert_eq!(decode(&mut deep.as_slice()), None);
        // As deep as the limit still reads.
        let mut ok = vec![0x81u8; DEPTH];
        ok.push(0x00);
        assert!(decode(&mut ok.as_slice()).is_some());
    }

    #[test]
    fn client_data_carries_the_challenge_as_base64url() {
        let raw = unb64("_-8=").unwrap();
        assert_eq!(raw, [0xFF, 0xEF]);
        assert_eq!(unb64("/+8").unwrap(), raw);
        let cd = String::from_utf8(client_data(&raw)).unwrap();
        assert!(cd.starts_with(r#"{"type":"webauthn.get","challenge":"_-8","#));
        let v: serde_json::Value = serde_json::from_str(&cd).unwrap();
        assert_eq!(v["origin"], "https://apple.com");
    }
}
