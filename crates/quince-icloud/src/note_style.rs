//! Formatting set over a stretch of a note, as Notes' Aa panel and checklist button set it:
//! a paragraph style, an indent, bold, italic, underline or strikethrough. Over the same runs
//! the desktop's editor writes ([`crate::ckdocument::Run`]) and in its shape: a paragraph's
//! style, indent, tick and list number are on every character of it, newline included (the
//! one Apple reads them from), and character formatting is on its letters only, never on a
//! newline, a line break or an attachment's character. The text itself is never touched, and
//! neither is anything else a run holds (links, colours, attachments).

use crate::ckdocument::Run;

/// The checklist style.
pub const CHECKLIST: u64 = 103;
/// The numbered list style (the only one a starting number belongs to).
pub const NUMBERED: u64 = 102;
/// How far in a line goes, as the desktop's editor and Notes allow.
pub const MAX_INDENT: u64 = 8;

/// Character formatting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Bold,
    Italic,
    Underline,
    Strike,
}

/// One change of formatting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Every paragraph the stretch touches set in one of Notes' styles: 0 title, 1 heading,
    /// 2 subheading, 4 monospaced, 100 bulleted, 101 dashed, 102 numbered, 103 checklist;
    /// none is body.
    Style(Option<u64>),
    /// A mark on, or off, over the stretch's letters.
    Mark(Mark, bool),
    /// Every paragraph the stretch touches indented by this many levels (outdented when
    /// negative), from none to [`MAX_INDENT`].
    Indent(i64),
}

fn is_list(style: Option<u64>) -> bool {
    matches!(style, Some(100..=103))
}

const NEWLINE: u16 = b'\n' as u16;
/// A line break inside a paragraph (Shift-Return), which the desktop keeps unmarked.
const LINE_BREAK: u16 = 0x2028;
/// The character an attachment stands on.
const ATTACHMENT: u16 = 0xFFFC;

/// `runs` over `text` with `formats` set, in order, over UTF-16 units `start..end`. Paragraph
/// changes reach every paragraph the stretch touches (with nothing selected, the one the
/// position is in; a stretch ending just past a newline stops at that line); marks reach the
/// letters inside the stretch. An empty line at the very end has no character to hold a
/// style yet, so it is left for the first one typed there. `None` when `runs` don't describe
/// `text`.
#[must_use]
pub fn restyle(
    text: &str,
    runs: &[Run],
    start: usize,
    end: usize,
    formats: &[Format],
) -> Option<Vec<Run>> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let total = units.len();
    if runs.iter().map(|r| r.length).sum::<u64>() != total as u64 {
        return None;
    }
    if total == 0 {
        return Some(Vec::new());
    }
    let (start, end) = (start.min(end).min(total), start.max(end).min(total));

    // The paragraphs touched: from the one holding `start` to the one holding the stretch's
    // last unit. Each one ends just past its newline, or at the end of the text.
    let line_start = |at: usize| {
        units[..at]
            .iter()
            .rposition(|&u| u == NEWLINE)
            .map_or(0, |i| i + 1)
    };
    let line_end = |at: usize| {
        units[at..]
            .iter()
            .position(|&u| u == NEWLINE)
            .map_or(total, |i| at + i + 1)
    };
    let last = if end > start { end - 1 } else { start };
    let paras_from = line_start(start);
    let paras_to = if last < total { line_end(last) } else { total };
    let mut paragraphs: Vec<(usize, usize)> = Vec::new();
    let mut at = paras_from;
    while at < paras_to {
        let stop = line_end(at);
        paragraphs.push((at, stop));
        at = stop;
    }
    let marks = formats.iter().any(|f| matches!(f, Format::Mark(..)));
    let paragraph_formats = formats.iter().any(|f| !matches!(f, Format::Mark(..)));

    // One run per unit only across what changes; the rest is copied as it is.
    let mut each: Vec<Run> = Vec::with_capacity(total);
    for r in runs {
        let n = usize::try_from(r.length).ok()?;
        each.extend(std::iter::repeat_n(
            Run {
                length: 1,
                ..r.clone()
            },
            n,
        ));
    }
    if paragraph_formats {
        for &(from, to) in &paragraphs {
            // A paragraph's setting is its last unit's (its newline), as Apple reads it.
            let mut p = each[to - 1].clone();
            for f in formats {
                match *f {
                    Format::Style(style) => {
                        p.checked = if style == Some(CHECKLIST) {
                            if p.style == Some(CHECKLIST) {
                                Some(p.checked.unwrap_or(false))
                            } else {
                                Some(false)
                            }
                        } else {
                            None
                        };
                        // Out of a list a line is not indented as one; a starting number
                        // belongs to a numbered list only.
                        if !is_list(style) {
                            p.indent = 0;
                        }
                        if style != Some(NUMBERED) {
                            p.start = None;
                        }
                        p.style = style;
                    }
                    Format::Indent(by) => {
                        let moved = i64::try_from(p.indent).unwrap_or(0).saturating_add(by);
                        p.indent = u64::try_from(moved.max(0)).unwrap_or(0).min(MAX_INDENT);
                    }
                    Format::Mark(..) => {}
                }
            }
            for unit in &mut each[from..to] {
                unit.style = p.style;
                unit.indent = p.indent;
                unit.checked = p.checked;
                unit.start = p.start;
                unit.quote = p.quote;
            }
        }
    }
    if marks {
        for (i, unit) in each.iter_mut().enumerate().take(end).skip(start) {
            if matches!(units[i], NEWLINE | LINE_BREAK | ATTACHMENT) {
                continue;
            }
            for f in formats {
                if let Format::Mark(mark, on) = *f {
                    match mark {
                        Mark::Bold => unit.bold = on,
                        Mark::Italic => unit.italic = on,
                        Mark::Underline => unit.underline = on,
                        Mark::Strike => unit.strike = on,
                    }
                }
            }
        }
    }

    let mut out: Vec<Run> = Vec::new();
    for unit in each {
        match out.last_mut() {
            Some(last)
                if *last
                    == Run {
                        length: last.length,
                        ..unit.clone()
                    } =>
            {
                last.length += 1
            }
            _ => out.push(unit),
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ckdocument::{replace_rich_in_base64, runs_from_base64, text_to_base64};

    fn body(length: u64) -> Run {
        Run {
            length,
            ..Run::default()
        }
    }

    /// Each unit's (style, indent, checked, bold), for comparing what sets what.
    fn each(runs: &[Run]) -> Vec<(Option<u64>, u64, Option<bool>, bool)> {
        runs.iter()
            .flat_map(|r| {
                std::iter::repeat_n((r.style, r.indent, r.checked, r.bold), r.length as usize)
            })
            .collect()
    }

    #[test]
    fn a_style_sets_the_whole_line_with_its_newline_and_only_it() {
        let text = "Groceries\nMilk\nEggs";
        let runs = vec![body(19)];
        // The cursor in "Milk", nothing selected.
        let out = restyle(text, &runs, 12, 12, &[Format::Style(Some(CHECKLIST))]).unwrap();
        let units = each(&out);
        assert!(
            units[..10].iter().all(|u| u.0.is_none()),
            "the title line changed"
        );
        assert!(
            units[10..15]
                .iter()
                .all(|u| *u == (Some(CHECKLIST), 0, Some(false), false)),
            "Milk and its newline are one unticked item"
        );
        assert!(units[15..].iter().all(|u| u.0.is_none()));
    }

    #[test]
    fn a_selection_ending_past_a_newline_stops_at_that_line() {
        let text = "One\nTwo\nThree";
        // "One\n" selected whole, as a paragraph is selected.
        let out = restyle(text, &[body(13)], 0, 4, &[Format::Style(Some(0))]).unwrap();
        let units = each(&out);
        assert!(units[..4].iter().all(|u| u.0 == Some(0)));
        assert!(units[4..].iter().all(|u| u.0.is_none()));
        // Across two lines: both.
        let out = restyle(text, &[body(13)], 2, 6, &[Format::Style(Some(100))]).unwrap();
        let units = each(&out);
        assert!(units[..8].iter().all(|u| u.0 == Some(100)));
        assert!(units[8..].iter().all(|u| u.0.is_none()));
    }

    #[test]
    fn a_tick_is_kept_through_a_checklist_restyle_and_dropped_out_of_one() {
        let item = Run {
            length: 5,
            style: Some(CHECKLIST),
            checked: Some(true),
            indent: 2,
            ..Run::default()
        };
        let out = restyle(
            "Milk\n",
            std::slice::from_ref(&item),
            0,
            0,
            &[Format::Style(Some(CHECKLIST))],
        )
        .unwrap();
        assert_eq!(
            out,
            vec![item.clone()],
            "already a checklist item: as it was"
        );
        let out = restyle(
            "Milk\n",
            std::slice::from_ref(&item),
            0,
            0,
            &[Format::Style(Some(100))],
        )
        .unwrap();
        assert_eq!(
            each(&out)[0],
            (Some(100), 2, None, false),
            "a list keeps its indent"
        );
        let out = restyle("Milk\n", &[item], 0, 0, &[Format::Style(None)]).unwrap();
        assert_eq!(
            each(&out)[0],
            (None, 0, None, false),
            "body is not indented as a list"
        );
    }

    #[test]
    fn a_starting_number_belongs_to_a_numbered_list_only() {
        let first = Run {
            length: 4,
            style: Some(NUMBERED),
            start: Some(5),
            ..Run::default()
        };
        let out = restyle("Ada\n", &[first], 0, 0, &[Format::Style(Some(100))]).unwrap();
        assert_eq!(out[0].start, None);
    }

    #[test]
    fn indent_stays_between_none_and_the_most() {
        let line = Run {
            length: 3,
            style: Some(100),
            ..Run::default()
        };
        let out = restyle(
            "Ada",
            std::slice::from_ref(&line),
            1,
            1,
            &[Format::Indent(-1)],
        )
        .unwrap();
        assert_eq!(out[0].indent, 0);
        let out = restyle("Ada", &[line], 1, 1, &[Format::Indent(20)]).unwrap();
        assert_eq!(out[0].indent, MAX_INDENT);
    }

    #[test]
    fn marks_reach_letters_only_never_newlines_line_breaks_or_attachments() {
        // "ab\u{2028}c\u{FFFC}\nd": a line break, an attachment and a newline in the stretch.
        let text = "ab\u{2028}c\u{FFFC}\nd";
        let picture = Run {
            length: 1,
            attachment: Some("Media/1".into()),
            ..Run::default()
        };
        let runs = vec![body(4), picture.clone(), body(2)];
        let out = restyle(text, &runs, 0, 7, &[Format::Mark(Mark::Bold, true)]).unwrap();
        let bold: Vec<bool> = each(&out).iter().map(|u| u.3).collect();
        assert_eq!(bold, [true, true, false, true, false, false, true]);
        // The attachment's own run is untouched: same id, one character, where it was.
        let at: Vec<&Run> = out.iter().filter(|r| r.attachment.is_some()).collect();
        assert_eq!(at, vec![&picture]);
        // And off again: back to the runs it began as.
        let back = restyle(text, &out, 0, 7, &[Format::Mark(Mark::Bold, false)]).unwrap();
        assert_eq!(back, runs);
    }

    #[test]
    fn links_and_colours_are_kept_through_a_restyle() {
        let linked = Run {
            length: 4,
            link: Some("https://example.com".into()),
            emphasis: Some(4),
            ..Run::default()
        };
        let out = restyle(
            "Site",
            std::slice::from_ref(&linked),
            0,
            4,
            &[Format::Style(Some(1)), Format::Mark(Mark::Italic, true)],
        )
        .unwrap();
        assert_eq!(
            out,
            vec![Run {
                style: Some(1),
                italic: true,
                ..linked
            }]
        );
    }

    #[test]
    fn the_empty_last_line_is_left_for_what_is_typed() {
        let out = restyle(
            "Milk\n",
            &[body(5)],
            5,
            5,
            &[Format::Style(Some(CHECKLIST))],
        )
        .unwrap();
        assert_eq!(out, vec![body(5)]);
        assert_eq!(
            restyle("", &[], 0, 0, &[Format::Style(Some(0))]),
            Some(Vec::new())
        );
    }

    #[test]
    fn runs_that_dont_describe_the_text_set_nothing() {
        assert_eq!(
            restyle("abc", &[body(2)], 0, 1, &[Format::Style(None)]),
            None
        );
    }

    /// Formatting written into a note and read back from it, as Apple and the desktop read it:
    /// every style and mark set here is what comes back, over the same text.
    #[test]
    fn a_formatted_note_reads_back_as_it_was_set() {
        let text = "Plan\nBuy milk\nCall Ada\nNotes";
        let original = text_to_base64(text);
        let units = text.encode_utf16().count();
        let mut runs = vec![body(units as u64)];
        for (start, end, f) in [
            (0, 0, Format::Style(Some(0))),
            (6, 6, Format::Style(Some(CHECKLIST))),
            (15, 15, Format::Style(Some(CHECKLIST))),
            (15, 15, Format::Indent(1)),
            (9, 13, Format::Mark(Mark::Bold, true)),
            (23, 28, Format::Mark(Mark::Strike, true)),
            (23, 23, Format::Style(Some(4))),
        ] {
            runs = restyle(text, &runs, start, end, &[f]).unwrap();
        }
        let written = replace_rich_in_base64(&original, text, &runs).expect("written");
        assert_eq!(
            crate::ckdocument::text_from_base64(&written).as_deref(),
            Some(text)
        );
        let read = runs_from_base64(&written);
        assert!(
            crate::notes::same_formatting(text, &read, &runs),
            "read back {read:?}\nset {runs:?}"
        );
        let units = each(&read);
        assert_eq!(units[0].0, Some(0));
        assert_eq!(units[4].0, Some(0), "the title's newline");
        assert_eq!(units[5], (Some(CHECKLIST), 0, Some(false), false));
        assert_eq!(units[9], (Some(CHECKLIST), 0, Some(false), true));
        assert_eq!(units[13], (Some(CHECKLIST), 0, Some(false), false));
        assert_eq!(units[14], (Some(CHECKLIST), 1, Some(false), false));
        assert_eq!(units[23].0, Some(4));
        assert!(read.iter().any(|r| r.strike));
    }
}
