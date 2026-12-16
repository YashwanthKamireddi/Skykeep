//! ANCS on the wire, as Apple's specification defines it ("Apple Notification Center Service",
//! developer.apple.com): the 8-byte events on Notification Source, the commands written to the
//! Control Point, and the answers on Data Source. An answer comes in pieces and carries no total
//! length, so only the list of attributes asked for says where it ends.

use std::fmt;

pub const SERVICE: u128 = 0x7905f431_b5ce_4e99_a40f_4b1e122d00d0;
pub const NOTIFICATION_SOURCE: u128 = 0x9fbf120d_6301_42d9_8c58_25e699a21dbd;
pub const CONTROL_POINT: u128 = 0x69d1d8f3_45e1_49a8_9821_9bbdfdaad9d9;
pub const DATA_SOURCE: u128 = 0x22eac6e9_24d6_4bb5_be44_b36ace7c7bfb;
/// Apple Media Service (now playing), on the same link. Only listed here.
pub const AMS: u128 = 0x89d3502b_0f36_433a_8ef4_c502ad55f8dc;
pub const BATTERY_SERVICE: u128 = sig(0x180f);
pub const BATTERY_LEVEL: u128 = sig(0x2a19);
pub const DEVICE_INFORMATION: u128 = sig(0x180a);
pub const MANUFACTURER_NAME: u128 = sig(0x2a29);
pub const MODEL_NUMBER: u128 = sig(0x2a24);

/// A Bluetooth SIG 16-bit UUID in its full 128-bit form.
pub const fn sig(short: u16) -> u128 {
    ((short as u128) << 96) | 0x0000_0000_0000_1000_8000_0080_5f9b_34fb
}

/// What a GATT service is, for the list printed once a link comes up.
pub fn service_name(uuid: u128) -> Option<&'static str> {
    Some(match uuid {
        SERVICE => "ANCS",
        AMS => "Apple Media",
        BATTERY_SERVICE => "Battery",
        DEVICE_INFORMATION => "Device Information",
        u if u == sig(0x1800) => "Generic Access",
        u if u == sig(0x1801) => "Generic Attribute",
        u if u == sig(0x1805) => "Current Time",
        0xd0611e78_bbb4_4591_a5f8_487910ae4366 => "Apple Continuity",
        0x9fa480e0_4967_4542_9390_d343dc5d04ae => "Apple Nearby",
        _ => return None,
    })
}

/// The longest title, subtitle and message asked for, in bytes. iOS cuts each at a character
/// boundary below it; MessageSize says how long the whole message was.
pub const TITLE_MAX: u16 = 128;
pub const SUBTITLE_MAX: u16 = 128;
pub const MESSAGE_MAX: u16 = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Added,
    Modified,
    Removed,
    Unknown(u8),
}

/// EventFlags: how the iPhone itself treats the notification.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags(pub u8);

impl Flags {
    pub const SILENT: u8 = 1 << 0;
    pub const IMPORTANT: u8 = 1 << 1;
    pub const PRE_EXISTING: u8 = 1 << 2;
    pub const POSITIVE_ACTION: u8 = 1 << 3;
    pub const NEGATIVE_ACTION: u8 = 1 << 4;

    pub fn has(self, bit: u8) -> bool {
        self.0 & bit != 0
    }
}

impl fmt::Display for Flags {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names = [
            (Self::SILENT, "silent"),
            (Self::IMPORTANT, "important"),
            (Self::PRE_EXISTING, "pre-existing"),
            (Self::POSITIVE_ACTION, "pos"),
            (Self::NEGATIVE_ACTION, "neg"),
        ];
        let mut said: Vec<String> = names
            .iter()
            .filter(|(bit, _)| self.has(*bit))
            .map(|(_, name)| (*name).to_string())
            .collect();
        let unknown = self.0 & !0b1_1111;
        if unknown != 0 {
            said.push(format!("0x{unknown:02x}"));
        }
        if said.is_empty() {
            f.write_str("no flags")
        } else {
            f.write_str(&said.join(", "))
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Category(pub u8);

impl Category {
    pub const INCOMING_CALL: u8 = 1;
}

impl fmt::Display for Category {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self.0 {
            0 => "Other",
            1 => "IncomingCall",
            2 => "MissedCall",
            3 => "Voicemail",
            4 => "Social",
            5 => "Schedule",
            6 => "Email",
            7 => "News",
            8 => "HealthAndFitness",
            9 => "BusinessAndFinance",
            10 => "Location",
            11 => "Entertainment",
            // Not in the specification; said by number so a value iOS added is not hidden.
            other => return write!(f, "category {other}"),
        };
        f.write_str(name)
    }
}

/// One Notification Source event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub kind: Kind,
    pub flags: Flags,
    pub category: Category,
    pub count: u8,
    pub uid: u32,
}

pub fn parse_event(bytes: &[u8]) -> Result<Event, String> {
    if bytes.len() < 8 {
        return Err(format!(
            "a Notification Source event of {} bytes (8 expected)",
            bytes.len()
        ));
    }
    Ok(Event {
        kind: match bytes[0] {
            0 => Kind::Added,
            1 => Kind::Modified,
            2 => Kind::Removed,
            other => Kind::Unknown(other),
        },
        flags: Flags(bytes[1]),
        category: Category(bytes[2]),
        count: bytes[3],
        uid: u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
    })
}

/// A notification's attributes, by their AttributeID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attr {
    AppId = 0,
    Title = 1,
    Subtitle = 2,
    Message = 3,
    MessageSize = 4,
    Date = 5,
    PositiveLabel = 6,
    NegativeLabel = 7,
}

impl Attr {
    /// Only these three take a maximum length. Sending one after any other makes iOS read its
    /// two bytes as two more attribute ids, and the whole answer goes wrong.
    fn max_len(self) -> Option<u16> {
        match self {
            Attr::Title => Some(TITLE_MAX),
            Attr::Subtitle => Some(SUBTITLE_MAX),
            Attr::Message => Some(MESSAGE_MAX),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Positive = 0,
    Negative = 1,
}

impl Action {
    pub fn word(self) -> &'static str {
        match self {
            Action::Positive => "pos",
            Action::Negative => "neg",
        }
    }
}

/// GetNotificationAttributes.
pub fn notification_attributes(uid: u32, attrs: &[Attr]) -> Vec<u8> {
    let mut out = vec![0];
    out.extend_from_slice(&uid.to_le_bytes());
    for attr in attrs {
        out.push(*attr as u8);
        if let Some(max) = attr.max_len() {
            out.extend_from_slice(&max.to_le_bytes());
        }
    }
    out
}

/// GetAppAttributes for the app's display name (AppAttributeID 0).
pub fn app_attributes(app_id: &str) -> Vec<u8> {
    let mut out = vec![1];
    out.extend(app_id.bytes().take_while(|b| *b != 0));
    out.push(0);
    out.push(0);
    out
}

/// PerformNotificationAction. iOS answers it with the write's own result, never on Data Source.
pub fn perform_action(uid: u32, action: Action) -> Vec<u8> {
    let mut out = vec![2];
    out.extend_from_slice(&uid.to_le_bytes());
    out.push(action as u8);
    out
}

/// What a Data Source answer is to, so its end can be found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    Notification { uid: u32, attrs: Vec<Attr> },
    App { app_id: String },
}

/// An assembled answer: each attribute's id and raw value, in the order they came.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub values: Vec<(u8, Vec<u8>)>,
}

impl Answer {
    pub fn text(&self, attr: u8) -> Option<String> {
        self.values
            .iter()
            .find(|(id, _)| *id == attr)
            .map(|(_, v)| String::from_utf8_lossy(v).into_owned())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Fed {
    /// Not all there yet.
    More,
    /// The whole answer; `extra` bytes came after its end.
    Done { answer: Answer, extra: usize },
    /// The start of an answer to something not asked (another app on this computer asking the
    /// same iPhone, or one that came after its request was given up on). Dropped.
    Foreign(String),
}

pub struct Assembler {
    asked: Asked,
    buf: Vec<u8>,
}

impl Assembler {
    pub fn new(asked: Asked) -> Self {
        Self {
            asked,
            buf: Vec::new(),
        }
    }

    pub fn feed(&mut self, chunk: &[u8]) -> Fed {
        self.buf.extend_from_slice(chunk);
        match self.parse() {
            Ok(None) => Fed::More,
            Ok(Some((answer, extra))) => Fed::Done { answer, extra },
            Err(why) => {
                self.buf.clear();
                Fed::Foreign(why)
            }
        }
    }

    fn parse(&self) -> Result<Option<(Answer, usize)>, String> {
        let b = &self.buf;
        if b.is_empty() {
            return Ok(None);
        }
        let (mut at, wanted) = match &self.asked {
            Asked::Notification { uid, attrs } => {
                if b[0] != 0 {
                    return Err(format!("an answer to command {}", b[0]));
                }
                if b.len() < 5 {
                    return Ok(None);
                }
                let got = u32::from_le_bytes([b[1], b[2], b[3], b[4]]);
                if got != *uid {
                    return Err(format!("an answer about #{got}"));
                }
                (5, attrs.len())
            }
            Asked::App { app_id } => {
                if b[0] != 1 {
                    return Err(format!("an answer to command {}", b[0]));
                }
                let id = app_id.as_bytes();
                match b[1..].iter().position(|c| *c == 0) {
                    Some(end) if &b[1..1 + end] == id => (end + 2, 1),
                    Some(end) => {
                        return Err(format!(
                            "an answer about app {:?}",
                            String::from_utf8_lossy(&b[1..1 + end])
                        ))
                    }
                    None if id.starts_with(&b[1..]) => return Ok(None),
                    None => return Err("an answer about another app".into()),
                }
            }
        };
        let mut values = Vec::with_capacity(wanted);
        while values.len() < wanted {
            if b.len() < at + 3 {
                return Ok(None);
            }
            let len = usize::from(u16::from_le_bytes([b[at + 1], b[at + 2]]));
            if b.len() < at + 3 + len {
                return Ok(None);
            }
            values.push((b[at], b[at + 3..at + 3 + len].to_vec()));
            at += 3 + len;
        }
        Ok(Some((Answer { values }, b.len() - at)))
    }
}

/// A notification's Date: the phone's own wall clock as "yyyyMMdd'T'HHmmSS", with no zone.
pub fn parse_date(text: &str) -> Option<jiff::civil::DateTime> {
    jiff::civil::DateTime::strptime("%Y%m%dT%H%M%S", text.trim()).ok()
}

/// An ATT error code, as the Control Point write failed with it.
pub fn att_error(code: u8) -> &'static str {
    match code {
        0x01 => "invalid handle",
        0x02 => "read not permitted",
        0x03 => "write not permitted",
        0x05 => "insufficient authentication",
        0x08 => "insufficient authorization",
        0x0e => "unlikely error",
        0x0f => "insufficient encryption",
        0xa0 => "ANCS: unknown command",
        0xa1 => "ANCS: invalid command",
        0xa2 => "ANCS: invalid parameter (no such notification now)",
        0xa3 => "ANCS: action failed",
        _ => "error",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sig_uuids_are_the_bluetooth_base() {
        assert_eq!(
            uuid::Uuid::from_u128(BATTERY_LEVEL).to_string(),
            "00002a19-0000-1000-8000-00805f9b34fb"
        );
        assert_eq!(
            uuid::Uuid::from_u128(SERVICE).to_string(),
            "7905f431-b5ce-4e99-a40f-4b1e122d00d0"
        );
    }

    #[test]
    fn an_event_reads_as_the_specification_lays_it_out() {
        let e = parse_event(&[0, 0b0001_0110, 4, 3, 0x2a, 0x01, 0, 0]).unwrap();
        assert_eq!(e.kind, Kind::Added);
        assert!(e.flags.has(Flags::IMPORTANT) && e.flags.has(Flags::PRE_EXISTING));
        assert!(e.flags.has(Flags::NEGATIVE_ACTION) && !e.flags.has(Flags::SILENT));
        assert_eq!(e.category.to_string(), "Social");
        assert_eq!((e.count, e.uid), (3, 0x012a));
        assert_eq!(e.flags.to_string(), "important, pre-existing, neg");
        assert_eq!(Category(12).to_string(), "category 12");
        assert!(parse_event(&[0; 7]).is_err());
    }

    #[test]
    fn only_title_subtitle_and_message_carry_a_length() {
        let cmd = notification_attributes(
            7,
            &[
                Attr::AppId,
                Attr::Title,
                Attr::Message,
                Attr::Date,
                Attr::NegativeLabel,
            ],
        );
        assert_eq!(cmd, [0, 7, 0, 0, 0, 0, 1, 128, 0, 3, 0, 4, 5, 7]);
        assert_eq!(perform_action(0x0102, Action::Negative), [2, 2, 1, 0, 0, 1]);
        assert_eq!(app_attributes("a.b"), [1, b'a', b'.', b'b', 0, 0]);
    }

    #[test]
    fn an_answer_in_pieces_ends_with_the_last_attribute_asked() {
        let asked = Asked::Notification {
            uid: 9,
            attrs: vec![Attr::AppId, Attr::Title],
        };
        let mut a = Assembler::new(asked);
        // Command 0, UID 9, AppId "com.x" (5 bytes), Title "Hi" (2 bytes), split anywhere.
        let whole = [
            0, 9, 0, 0, 0, 0, 5, 0, b'c', b'o', b'm', b'.', b'x', 1, 2, 0, b'H', b'i',
        ];
        for cut in [1, 4, 7, 14, 17] {
            let mut a2 = Assembler::new(a.asked.clone());
            assert_eq!(a2.feed(&whole[..cut]), Fed::More, "cut at {cut}");
            match a2.feed(&whole[cut..]) {
                Fed::Done { answer, extra } => {
                    assert_eq!(answer.text(0).as_deref(), Some("com.x"));
                    assert_eq!(answer.text(1).as_deref(), Some("Hi"));
                    assert_eq!(extra, 0);
                }
                other => panic!("cut at {cut}: {other:?}"),
            }
        }
        assert!(matches!(a.feed(&whole), Fed::Done { .. }));
    }

    #[test]
    fn an_empty_attribute_still_counts() {
        let mut a = Assembler::new(Asked::Notification {
            uid: 1,
            attrs: vec![Attr::Subtitle, Attr::Date],
        });
        let answer = [0, 1, 0, 0, 0, 2, 0, 0, 5, 1, 0, b'x'];
        match a.feed(&answer) {
            Fed::Done { answer, .. } => {
                assert_eq!(answer.text(2).as_deref(), Some(""));
                assert_eq!(answer.text(5).as_deref(), Some("x"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_answer_about_something_else_is_foreign() {
        let mut a = Assembler::new(Asked::Notification {
            uid: 1,
            attrs: vec![Attr::AppId],
        });
        assert!(matches!(a.feed(&[0, 2, 0, 0, 0, 0, 0, 0]), Fed::Foreign(_)));
        // What was dropped does not linger: the real answer after it still assembles.
        assert!(matches!(
            a.feed(&[0, 1, 0, 0, 0, 0, 1, 0, b'a']),
            Fed::Done { .. }
        ));
        let mut app = Assembler::new(Asked::App {
            app_id: "com.apple.MobileSMS".into(),
        });
        assert!(matches!(app.feed(&[1, b'x', 0]), Fed::Foreign(_)));
        assert_eq!(app.feed(&[1, b'c', b'o', b'm']), Fed::More);
        let mut rest = b".apple.MobileSMS\0".to_vec();
        rest.extend_from_slice(&[0, 8, 0]);
        rest.extend_from_slice(b"Messages");
        match app.feed(&rest) {
            Fed::Done { answer, .. } => assert_eq!(answer.text(0).as_deref(), Some("Messages")),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_date_is_the_phones_wall_clock() {
        let d = parse_date("20261212T104103").unwrap();
        assert_eq!(d.to_string(), "2026-12-12T10:41:03");
        assert!(parse_date("2026-12-12").is_none());
    }
}
