//! Verification codes: the six digits a site asks for after the password (RFC 6238, TOTP).
//!
//! A site hands out a setup key once, as a QR code or as text ("JBSW Y3DP EHPK 3PXP"), and both
//! sides then make the same code from it and the time. Apple's Passwords keeps the key with the
//! account and shows the code with a countdown; so does this. The key is a secret like the
//! password: whoever has it makes the codes.
//!
//! What other apps got wrong, and is tested here: keys printed with spaces, lower case or `=`
//! padding are the same key (keepassxc #14209 added padding other apps then refused); a bare key
//! and an `otpauth://` link are each read as what they are, never one inside the other
//! (keepassxc #9847, #10368); 7-digit, 10-second and SHA-256/512 setups (Authy's) make the
//! codes their sites expect (keepassxc #11583); and a kind of code this can't make — HOTP
//! counters, Steam's letters (keepassxc #7382) — is refused when it is added, rather than
//! saved to show wrong codes.

use crate::{Error, Result, Secret};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// What a setup link (`otpauth://totp/…`, as a QR code holds it) says, beyond the setup itself:
/// the names the New sheet starts with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub totp: Totp,
    /// Who issued it ("GitHub"): the item's title.
    pub issuer: Option<String>,
    /// The account ("me@example.com"): the item's user name.
    pub account: Option<String>,
}

/// The hash the site chose. Nearly every site uses SHA-1, which is still sound inside HMAC.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Algorithm {
    #[default]
    Sha1,
    Sha256,
    Sha512,
}

/// A verification code's setup: the key, and how codes are made from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Totp {
    /// The setup key, base32 as sites give it: upper case, no spaces, no padding.
    pub key: Secret,
    /// How long a code is: 6, 7 or 8 digits.
    pub digits: u32,
    /// Seconds each code lasts.
    pub period: u64,
    pub algorithm: Algorithm,
}

impl Totp {
    /// The setup key a person typed or pasted, with the defaults nearly every site uses (six
    /// digits, thirty seconds, SHA-1). Spaces, dashes, lower case and `=` padding are what
    /// sites print, so they are taken as the same key.
    pub fn from_setup_key(typed: &str) -> Result<Self> {
        let key: String = typed
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-' && *c != '=')
            .map(|c| c.to_ascii_uppercase())
            .collect();
        let key = Secret::new(key);
        decode(key.expose()).ok_or(Error::BadSetupKey)?;
        Ok(Self {
            key,
            digits: 6,
            period: 30,
            algorithm: Algorithm::Sha1,
        })
    }

    /// A setup link, as a QR code or a site's "can't scan?" link gives it (Google's Key Uri
    /// Format): `otpauth://totp/Issuer:account?secret=…&issuer=…&digits=…&period=…&algorithm=…`.
    pub fn from_link(link: &str) -> Result<Link> {
        let url = url::Url::parse(link.trim()).map_err(|_| Error::BadSetupKey)?;
        if !url.scheme().eq_ignore_ascii_case("otpauth") {
            return Err(Error::BadSetupKey);
        }
        match url.host_str().map(str::to_ascii_lowercase).as_deref() {
            Some("totp") => {}
            Some("hotp") => return Err(Error::Unsupported("counter-based (HOTP) codes")),
            _ => return Err(Error::BadSetupKey),
        }
        let mut totp: Option<Totp> = None;
        let (mut digits, mut period, mut algorithm) = (6, 30, Algorithm::Sha1);
        let mut issuer = None;
        for (name, value) in url.query_pairs() {
            match name.to_ascii_lowercase().as_str() {
                "secret" => totp = Some(Self::from_setup_key(&value)?),
                "issuer" => issuer = Some(value.trim().to_owned()).filter(|v| !v.is_empty()),
                "digits" => digits = value.parse().map_err(|_| Error::BadSetupKey)?,
                "period" => period = value.parse().map_err(|_| Error::BadSetupKey)?,
                "algorithm" => {
                    algorithm = match value.to_ascii_uppercase().as_str() {
                        "SHA1" => Algorithm::Sha1,
                        "SHA256" => Algorithm::Sha256,
                        "SHA512" => Algorithm::Sha512,
                        _ => return Err(Error::Unsupported("that code's hash")),
                    }
                }
                "encoder" => return Err(Error::Unsupported("Steam Guard codes")),
                _ => {}
            }
        }
        if !(6..=8).contains(&digits) || period == 0 {
            return Err(Error::Unsupported("codes of that length or period"));
        }
        let mut totp = totp.ok_or(Error::BadSetupKey)?;
        (totp.digits, totp.period, totp.algorithm) = (digits, period, algorithm);

        // The label is "Issuer:account", or just the account; either part may be escaped.
        let label = percent_encoding::percent_decode_str(url.path().trim_start_matches('/'))
            .decode_utf8_lossy()
            .into_owned();
        let (from_label, account) = match label.split_once(':') {
            Some((i, a)) => (Some(i.trim().to_owned()), a.trim().to_owned()),
            None => (None, label.trim().to_owned()),
        };
        Ok(Link {
            totp,
            issuer: issuer.or(from_label.filter(|i| !i.is_empty())),
            account: Some(account).filter(|a| !a.is_empty()),
        })
    }

    /// The setup from the key's raw bytes, as a QR code's `otpauth://` link carries them once
    /// decoded.
    #[must_use]
    pub fn from_bytes(key: &[u8], digits: u32, period: u64, algorithm: Algorithm) -> Self {
        Self {
            key: encode(key),
            digits,
            period,
            algorithm,
        }
    }

    /// The code at `unix` seconds. A setup that can make no code (a key that isn't base32, a
    /// period of zero, a length outside 6–8) is [`Error::Damaged`]: it came from a broken item,
    /// since [`Totp::from_setup_key`] makes none.
    pub fn code_at(&self, unix: u64) -> Result<Secret> {
        if self.period == 0 || !(6..=8).contains(&self.digits) {
            return Err(Error::Damaged);
        }
        let key = decode(self.key.expose()).ok_or(Error::Damaged)?;
        let counter = (unix / self.period).to_be_bytes();
        let mac = match self.algorithm {
            Algorithm::Sha1 => sign::<Hmac<sha1::Sha1>>(&key, &counter)?,
            Algorithm::Sha256 => sign::<Hmac<sha2::Sha256>>(&key, &counter)?,
            Algorithm::Sha512 => sign::<Hmac<sha2::Sha512>>(&key, &counter)?,
        };
        // RFC 4226 §5.3: four bytes from where the last nibble points, top bit dropped.
        let at = usize::from(mac[mac.len() - 1] & 0x0f);
        let word = u32::from_be_bytes([mac[at] & 0x7f, mac[at + 1], mac[at + 2], mac[at + 3]]);
        let code = word % 10u32.pow(self.digits);
        Ok(Secret::new(format!(
            "{code:0width$}",
            width = self.digits as usize
        )))
    }

    /// Seconds the code at `unix` has left: the countdown beside it.
    #[must_use]
    pub fn remaining(&self, unix: u64) -> u64 {
        if self.period == 0 {
            return 0;
        }
        self.period - unix % self.period
    }
}

fn sign<M: Mac + hmac::digest::KeyInit>(key: &[u8], message: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let mut mac = <M as Mac>::new_from_slice(key).map_err(|_| Error::Damaged)?;
    mac.update(message);
    Ok(Zeroizing::new(mac.finalize().into_bytes().to_vec()))
}

const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// Base32 (RFC 4648) of `bytes`, unpadded, as setup keys are written.
fn encode(bytes: &[u8]) -> Secret {
    // Sized up front: a string that grew would leave copies of the key behind in freed memory.
    let mut out = String::with_capacity(bytes.len().div_ceil(5) * 8);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &b in bytes {
        acc = (acc << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(ALPHABET[((acc >> bits) & 31) as usize]));
        }
        acc &= (1 << bits) - 1;
    }
    if bits > 0 {
        out.push(char::from(ALPHABET[((acc << (5 - bits)) & 31) as usize]));
    }
    Secret::new(out)
}

/// The bytes of a base32 key, or `None` when it isn't one (or is empty).
fn decode(text: &str) -> Option<Zeroizing<Vec<u8>>> {
    let mut out = Zeroizing::new(Vec::with_capacity(text.len() * 5 / 8 + 1));
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'2'..=b'7' => c - b'2' + 26,
            _ => return None,
        };
        acc = (acc << 5) | u32::from(value);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base32_matches_rfc_4648() {
        assert_eq!(encode(b"foobar").expose(), "MZXW6YTBOI");
        assert_eq!(encode(b"f").expose(), "MY");
        assert_eq!(decode("MZXW6YTBOI").unwrap().as_slice(), b"foobar");
        assert!(decode("").is_none());
        assert!(decode("MZ1W").is_none(), "1 is not base32");
    }

    #[test]
    fn a_setup_key_is_taken_however_it_was_printed() {
        let typed = Totp::from_setup_key("mzxw 6ytb-oi==").unwrap();
        assert_eq!(typed.key.expose(), "MZXW6YTBOI");
        assert_eq!((typed.digits, typed.period), (6, 30));
        assert_eq!(Totp::from_setup_key("not a key!"), Err(Error::BadSetupKey));
        assert_eq!(Totp::from_setup_key("  "), Err(Error::BadSetupKey));
    }

    /// The test vectors of RFC 6238, Appendix B: every algorithm, eight digits.
    #[test]
    fn codes_match_rfc_6238() {
        let sha1 = Totp::from_bytes(b"12345678901234567890", 8, 30, Algorithm::Sha1);
        let sha256 = Totp::from_bytes(
            b"12345678901234567890123456789012",
            8,
            30,
            Algorithm::Sha256,
        );
        let sha512 = Totp::from_bytes(
            b"1234567890123456789012345678901234567890123456789012345678901234",
            8,
            30,
            Algorithm::Sha512,
        );
        let table: [(u64, &str, &str, &str); 6] = [
            (59, "94287082", "46119246", "90693936"),
            (1_111_111_109, "07081804", "68084774", "25091201"),
            (1_111_111_111, "14050471", "67062674", "99943326"),
            (1_234_567_890, "89005924", "91819424", "93441116"),
            (2_000_000_000, "69279037", "90698825", "38618901"),
            (20_000_000_000, "65353130", "77737706", "47863826"),
        ];
        for (t, a, b, c) in table {
            assert_eq!(sha1.code_at(t).unwrap().expose(), a, "sha1 at {t}");
            assert_eq!(sha256.code_at(t).unwrap().expose(), b, "sha256 at {t}");
            assert_eq!(sha512.code_at(t).unwrap().expose(), c, "sha512 at {t}");
        }
    }

    #[test]
    fn six_digit_codes_keep_their_leading_zeros() {
        // The RFC's 07081804 at six digits is 081804: the zero stays.
        let six = Totp::from_bytes(b"12345678901234567890", 6, 30, Algorithm::Sha1);
        assert_eq!(six.code_at(1_111_111_109).unwrap().expose(), "081804");
    }

    #[test]
    fn the_countdown_runs_to_the_next_code() {
        let t = Totp::from_setup_key("MZXW6YTBOI").unwrap();
        assert_eq!(t.remaining(60), 30);
        assert_eq!(t.remaining(89), 1);
        assert_eq!(t.code_at(60).unwrap(), t.code_at(89).unwrap());
    }

    #[test]
    fn a_setup_link_is_read_whole() {
        let link = Totp::from_link(
            "otpauth://totp/ACME%20Co:john.doe%40email.com?secret=HXDMVJECJJWSRB3HWIZR4IFUGFTMXBOZ\
             &issuer=ACME%20Co&algorithm=SHA256&digits=8&period=60",
        )
        .unwrap();
        assert_eq!(link.issuer.as_deref(), Some("ACME Co"));
        assert_eq!(link.account.as_deref(), Some("john.doe@email.com"));
        assert_eq!(link.totp.key.expose(), "HXDMVJECJJWSRB3HWIZR4IFUGFTMXBOZ");
        assert_eq!(
            (link.totp.digits, link.totp.period, link.totp.algorithm),
            (8, 60, Algorithm::Sha256)
        );

        let bare = Totp::from_link("otpauth://totp/someone?secret=mzxw6ytboi").unwrap();
        assert_eq!(
            (bare.issuer, bare.account.as_deref()),
            (None, Some("someone"))
        );
        assert_eq!((bare.totp.digits, bare.totp.period), (6, 30));
    }

    #[test]
    fn authy_style_setups_make_their_codes() {
        let link =
            Totp::from_link("otpauth://totp/x?secret=MZXW6YTBOI&digits=7&period=10").unwrap();
        let code = link.totp.code_at(1_000_000).unwrap();
        assert_eq!(code.expose().len(), 7);
        assert_eq!(link.totp.remaining(1_000_000), 10);
    }

    #[test]
    fn codes_this_cannot_make_are_refused_when_added() {
        let refused = |l: &str| Totp::from_link(l).unwrap_err();
        assert!(matches!(
            refused("otpauth://hotp/x?secret=MZXW6YTBOI&counter=1"),
            Error::Unsupported(_)
        ));
        assert!(matches!(
            refused("otpauth://totp/Steam:me?secret=MZXW6YTBOI&encoder=steam"),
            Error::Unsupported(_)
        ));
        assert!(matches!(
            refused("otpauth://totp/x?secret=MZXW6YTBOI&algorithm=MD5"),
            Error::Unsupported(_)
        ));
        assert!(matches!(
            refused("otpauth://totp/x?secret=MZXW6YTBOI&digits=10"),
            Error::Unsupported(_)
        ));
        assert_eq!(refused("otpauth://totp/x?issuer=nokey"), Error::BadSetupKey);
        assert_eq!(
            refused("https://example.com/?secret=MZXW6YTBOI"),
            Error::BadSetupKey
        );
        assert_eq!(
            refused("MZXW6YTBOI"),
            Error::BadSetupKey,
            "a bare key is not a link"
        );
    }

    #[test]
    fn a_broken_setup_makes_no_code() {
        let mut t = Totp::from_setup_key("MZXW6YTBOI").unwrap();
        t.period = 0;
        assert_eq!(t.code_at(1), Err(Error::Damaged));
        let mut t = Totp::from_setup_key("MZXW6YTBOI").unwrap();
        t.digits = 12;
        assert_eq!(t.code_at(1), Err(Error::Damaged));
    }
}
