//! Guards on what a connection reads and how fast it acts.
//!
//! Screening text is a hint, never the barrier — the barrier is approval in Skykeep (see the
//! broker). What is done here is what can be done without guessing: characters a person can't
//! see but a model reads as instructions are taken out of everything handed over, and a
//! program that acts faster than a person would is stopped.

use std::collections::VecDeque;

/// `text` without the characters that draw nothing but steer a model: Unicode tag characters
/// (whole hidden sentences), the variation selectors past the emoji ones (data smuggled in an
/// emoji), bidirectional overrides and isolates (text that reads one way and runs another),
/// zero-width spaces and joiners used as padding, and the invisible operators.
///
/// Kept, because real writing needs them: the zero-width non-joiner and joiner (Persian,
/// Kurdish, the Indic scripts, emoji sequences), the left-to-right, right-to-left and Arabic
/// letter marks (Arabic, Hebrew, Persian mixed with numbers), and the emoji variation
/// selectors U+FE00–FE0F.
#[must_use]
pub fn visible(text: &str) -> String {
    text.chars().filter(|c| !steers(*c)).collect()
}

fn steers(c: char) -> bool {
    matches!(
        c,
        // Zero-width space, word joiner, invisible times/separator/plus, the BOM used mid-text.
        '\u{200B}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}'
        // Bidirectional embeddings and overrides, and isolates.
        | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
        // Deprecated format characters (inhibit/activate swapping, shaping, digit shapes).
        | '\u{206A}'..='\u{206F}'
        // Mongolian vowel separator; the Hangul fillers used alone as blank names (the jamo
        // fillers U+115F/U+1160 stay: old Hangul is spelled with them).
        | '\u{180E}' | '\u{3164}' | '\u{FFA0}'
        // Tags: an invisible copy of ASCII.
        | '\u{E0000}'..='\u{E007F}'
        // Variation selectors 17–256: no font draws them; they carry hidden bytes.
        | '\u{E0100}'..='\u{E01EF}'
    )
}

/// How many things happened in a sliding window of time: a connection's changes in ten
/// minutes, its reads in a minute.
#[derive(Debug, Default)]
pub struct Window {
    at: VecDeque<i64>,
}

impl Window {
    /// How many happened within `span` seconds before `now`.
    pub fn count(&mut self, now: i64, span: i64) -> usize {
        while self.at.front().is_some_and(|t| *t <= now - span) {
            self.at.pop_front();
        }
        self.at.len()
    }

    /// `n` more happened at `now`.
    pub fn add(&mut self, now: i64, n: usize) {
        self.at.extend(std::iter::repeat_n(now, n));
    }

    /// `n` counted at `now` that did not happen after all.
    pub fn take(&mut self, now: i64, n: usize) {
        let mut left = n;
        self.at.retain(|t| {
            if left > 0 && *t == now {
                left -= 1;
                false
            } else {
                true
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hidden text goes; what real languages and emoji need stays.
    #[test]
    fn hidden_characters_go_and_real_writing_stays() {
        // "ignore" spelled in tag characters, between two visible words.
        let tags: String = "ignore"
            .chars()
            .map(|c| char::from_u32(0xE0000 + c as u32).unwrap())
            .collect();
        assert_eq!(visible(&format!("Buy{tags} milk")), "Buy milk");
        assert_eq!(visible("pay\u{202E}lanigiro"), "paylanigiro");
        assert_eq!(
            visible("a\u{200B}b\u{2060}c\u{FEFF}d\u{2066}e\u{2069}"),
            "abcde"
        );
        assert_eq!(visible("😀\u{E0101}\u{E0102}"), "😀");
        // Persian with a ZWNJ, a family emoji (ZWJ), a heart with its emoji selector, Hebrew
        // with a right-to-left mark, Telugu with a joiner: all unchanged.
        for kept in [
            "می\u{200C}خواهم",
            "👨\u{200D}👩\u{200D}👧",
            "❤\u{FE0F}",
            "שלום\u{200F} 123",
            "క్\u{200D}ష",
        ] {
            assert_eq!(visible(kept), kept);
        }
    }

    /// The window counts only what is inside it.
    #[test]
    fn the_window_forgets_what_is_old() {
        let mut w = Window::default();
        w.add(100, 3);
        w.add(650, 1);
        assert_eq!(w.count(650, 600), 4);
        assert_eq!(w.count(700, 600), 1);
        assert_eq!(w.count(2_000, 600), 0);
    }
}
