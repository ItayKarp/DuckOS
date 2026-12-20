//! Cutting text that has right-to-left letters so that it fits its box.
//!
//! The toolkit shortens a line that is too wide by dropping what sticks out
//! at one side of the picture and drawing "…" there. For a line in one
//! direction that side is the end of the text, which is right. A line that
//! mixes directions is not drawn in the order it is read: in
//! "אל תלכי מכאן (Live at TEDER)" the Hebrew is on the right and the English
//! phrase on the left, reading left to right, so the left edge of the picture
//! is the *start* of "Live at TEDER". The toolkit cut there and showed
//! "…EDER) אל תלכי מכאן".
//!
//! So text with any right-to-left letter is cut here instead, in reading
//! order: the longest beginning of the text that fits with "…" after it. The
//! toolkit then finds nothing to shorten. Text with no such letter is left to
//! the toolkit, which does it correctly and for nothing.

use std::cell::RefCell;
use std::collections::HashMap;

use slint::SharedString;

/// How a piece of text is drawn, as far as its width goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Style {
    pub size: f32,
    pub weight: i32,
    pub spacing: f32,
}

impl Style {
    pub const fn new(size: f32, weight: i32) -> Style {
        Style {
            size,
            weight,
            spacing: 0.0,
        }
    }
}

/// Left-to-right mark and right-to-left mark: invisible, but they have a
/// direction, which the "…" beside them takes.
const LRM: char = '\u{200E}';
const RLM: char = '\u{200F}';

/// A letter of a right-to-left script (Hebrew, Arabic, Syriac, Thaana, N'Ko
/// and their presentation forms).
pub(crate) fn is_rtl(c: char) -> bool {
    matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}')
        && !is_mark(c)
        && c.is_alphabetic()
}

/// Whether the text has any right-to-left letter, i.e. whether DACOS cuts it.
pub(crate) fn has_rtl(text: &str) -> bool {
    text.chars().any(is_rtl)
}

/// Whether the text as a whole reads right to left: its first letter decides,
/// as it does for the toolkit when it orders the line. Such a line is set
/// against the right edge of its box.
pub(crate) fn reads_rtl(text: &str) -> bool {
    text.chars()
        .find(|&c| c.is_alphabetic() && !is_mark(c))
        .is_some_and(is_rtl)
}

/// A mark that sits on the letter before it (accents, Hebrew points, Arabic
/// vowel signs). A cut must not fall between a letter and its marks.
fn is_mark(c: char) -> bool {
    matches!(c,
        '\u{0300}'..='\u{036F}'
        | '\u{0591}'..='\u{05BD}'
        | '\u{05BF}'
        | '\u{05C1}'..='\u{05C2}'
        | '\u{05C4}'..='\u{05C5}'
        | '\u{05C7}'
        | '\u{0610}'..='\u{061A}'
        | '\u{064B}'..='\u{065F}'
        | '\u{0670}'
        | '\u{06D6}'..='\u{06DC}'
        | '\u{200D}'
        | '\u{FE00}'..='\u{FE0F}')
}

/// The first `end` bytes of `text` with "…" after them.
///
/// The "…" has no direction of its own, and left alone it goes to the far
/// end of the whole line, which in a mixed line can be away from the word
/// that was cut. A mark of the direction of the last letter kept is put
/// after it, so it stays against that letter: "Live at T…", not "…" at the
/// other side of the Hebrew.
fn shortened(text: &str, end: usize) -> String {
    let kept = text[..end].trim_end();
    let mut out = String::with_capacity(kept.len() + 6);
    out.push_str(kept);
    out.push('…');
    // Points count as alphabetic; the letter under them is what matters.
    match kept
        .chars()
        .rev()
        .find(|&c| c.is_alphabetic() && !is_mark(c))
    {
        Some(c) if is_rtl(c) => out.push(RLM),
        Some(_) => out.push(LRM),
        None => {}
    }
    out
}

/// The longest beginning of `text` that `fits` once "…" is added, or just
/// "…" if nothing does. `text` itself is known not to fit.
pub(crate) fn cut(text: &str, fits: impl Fn(&str) -> bool) -> String {
    // Places the text may be cut: after a character, unless marks follow it.
    let mut ends: Vec<usize> = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let followed_by_mark = chars.peek().is_some_and(|&(_, next)| is_mark(next));
        if !followed_by_mark && !c.is_whitespace() {
            ends.push(at + c.len_utf8());
        }
    }
    // The whole text does not fit, so at least its last piece goes.
    ends.pop();

    // Width grows with length, so the pieces that fit come first.
    let (mut low, mut high) = (0, ends.len());
    while low < high {
        let middle = (low + high) / 2;
        if fits(&shortened(text, ends[middle])) {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    match low.checked_sub(1) {
        Some(last) => shortened(text, ends[last]),
        None => "…".to_string(),
    }
}

/// A box and a style, as a key: size, weight, spacing, width.
type Drawing = (u32, i32, u32, u32);

/// Remembers what was cut to what, so a row that scrolls away and back, or a
/// frame that asks again, costs a look-up and not a measurement.
#[derive(Default)]
pub(crate) struct Fitter {
    cache: RefCell<HashMap<Drawing, HashMap<String, SharedString>>>,
    entries: std::cell::Cell<usize>,
    measured: std::cell::Cell<u64>,
}

/// More cut texts than this are not kept: the cache is emptied and starts
/// again. A screenful is at most a few dozen.
const CACHE_LIMIT: usize = 2000;

impl Fitter {
    /// `text` as it should be handed to the toolkit to be drawn in a box
    /// `width` wide. `measure` gives the width a text would take.
    pub fn fit(
        &self,
        text: &str,
        style: Style,
        width: f32,
        measure: impl Fn(&str, Style) -> f32,
    ) -> SharedString {
        if !has_rtl(text) {
            return text.into();
        }
        let key = (
            style.size.to_bits(),
            style.weight,
            style.spacing.to_bits(),
            width.to_bits(),
        );
        if let Some(known) = self.cache.borrow().get(&key).and_then(|m| m.get(text)) {
            return known.clone();
        }
        let measure = |candidate: &str| {
            self.measured.set(self.measured.get() + 1);
            measure(candidate, style)
        };
        let fitted: SharedString = if measure(text) <= width {
            text.into()
        } else {
            cut(text, |candidate| measure(candidate) <= width).into()
        };
        if self.entries.get() >= CACHE_LIMIT {
            self.cache.borrow_mut().clear();
            self.entries.set(0);
        }
        self.entries.set(self.entries.get() + 1);
        self.cache
            .borrow_mut()
            .entry(key)
            .or_default()
            .insert(text.to_string(), fitted.clone());
        fitted
    }

    /// How many times a text has been measured. For tests and tuning.
    pub fn measured(&self) -> u64 {
        self.measured.get()
    }
}

/// `text` in lines no wider than `width`, broken between words. A word that
/// is wider than that has a line to itself. `measure` gives a text's width;
/// it is asked about each word once, since asking takes the player long.
pub fn wrap(text: &str, width: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    // A space at the end of a text may not be counted.
    let space = measure("a a") - 2.0 * measure("a");
    let mut lines = vec![String::new()];
    let mut used = 0.0;
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("there is one from the start");
        let wide = measure(word);
        if line.is_empty() {
            line.push_str(word);
            used = wide;
        } else if used + space + wide <= width {
            line.push(' ');
            line.push_str(word);
            used += space + wide;
        } else {
            lines.push(word.to_string());
            used = wide;
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ruler for tests: every character is one unit wide, marks none.
    fn width(text: &str) -> f32 {
        text.chars()
            .filter(|&c| !is_mark(c) && c != LRM && c != RLM)
            .count() as f32
    }

    #[test]
    fn text_without_right_to_left_letters_is_left_alone() {
        let fitter = Fitter::default();
        let long = "A very long English title that cannot fit";
        let out = fitter.fit(long, Style::new(17.0, 400), 10.0, |t, _| width(t));
        assert_eq!(out.as_str(), long);
        assert_eq!(fitter.measured(), 0, "nothing was measured for it");
        assert!(!has_rtl("Feeling Good (из фильма) 2024"));
        assert!(has_rtl("Live אל"));
    }

    #[test]
    fn the_first_letter_says_which_way_a_line_reads() {
        assert!(reads_rtl("עומס יתר"));
        assert!(reads_rtl("אל תלכי מכאן (Live at TEDER)"));
        assert!(reads_rtl("2019 רמיקס"), "digits do not decide");
        assert!(reads_rtl("(שלום)"));
        assert!(!reads_rtl("Live at TEDER: אל תלכי מכאן"));
        assert!(!reads_rtl("Yellow"));
        assert!(!reads_rtl("1979"));
        assert!(!reads_rtl(""));
    }

    #[test]
    fn text_that_fits_is_not_changed() {
        let fitter = Fitter::default();
        let out = fitter.fit("עומס יתר", Style::new(17.0, 400), 20.0, |t, _| {
            width(t)
        });
        assert_eq!(out.as_str(), "עומס יתר");
    }

    #[test]
    fn a_mixed_title_loses_its_end_not_its_middle() {
        let title = "אל תלכי מכאן (Live at TEDER)";
        // Room for 22 characters: 21 of the title and the "…".
        let out = cut(title, |t| width(t) <= 22.0);
        assert_eq!(out, format!("אל תלכי מכאן (Live at{}{}", '…', LRM));
        assert!(title.starts_with(out.trim_end_matches([LRM, '…'])));
    }

    #[test]
    fn the_dots_take_the_direction_of_the_last_letter_kept() {
        // Cut inside the Hebrew: a right-to-left mark follows.
        let out = cut("Live at TEDER אל תלכי מכאן", |t| width(t) <= 19.0);
        assert_eq!(out, format!("Live at TEDER אל ת{}{}", '…', RLM));
        // Digits have no direction of their own: the letter before decides.
        let out = cut("רמיקס 2019 חדש", |t| width(t) <= 9.0);
        assert_eq!(out, format!("רמיקס 20{}{}", '…', RLM));
    }

    #[test]
    fn no_space_is_left_before_the_dots() {
        let out = cut("שלום עולם", |t| width(t) <= 6.0);
        assert_eq!(out, format!("שלום{}{}", '…', RLM));
    }

    #[test]
    fn a_letter_is_not_parted_from_its_points() {
        // Shin with a dot and a vowel point, then two more pointed letters.
        let pointed = "שָׁלוֹם";
        for room in 1..8 {
            let out = cut(pointed, |t| width(t) <= room as f32);
            let kept = out.trim_end_matches([RLM, '…']);
            let next = pointed[kept.len()..].chars().next();
            assert!(
                !next.is_some_and(is_mark),
                "cut before a point with room for {room}: {out:?}"
            );
        }
    }

    #[test]
    fn when_nothing_fits_only_the_dots_are_left() {
        assert_eq!(cut("שלום", |_| false), "…");
    }

    #[test]
    fn a_text_is_measured_once_and_then_remembered() {
        let fitter = Fitter::default();
        let title = "אל תלכי מכאן (Live at TEDER)";
        let style = Style::new(17.0, 400);
        let first = fitter.fit(title, style, 16.0, |t, _| width(t));
        let after_first = fitter.measured();
        assert!(after_first > 1);
        let again = fitter.fit(title, style, 16.0, |t, _| width(t));
        assert_eq!(first, again);
        assert_eq!(fitter.measured(), after_first);
        // Another box is another answer.
        let wider = fitter.fit(title, style, 20.0, |t, _| width(t));
        assert_ne!(first, wider);
    }

    #[test]
    fn a_text_is_broken_between_words() {
        let ten = |text: &str| text.chars().count() as f32;
        let lines = |text| wrap(text, 10.0, ten);
        assert_eq!(lines("one two three four"), ["one two", "three four"]);
        assert_eq!(lines("a considerable one"), ["a", "considerable", "one"]);
        assert_eq!(lines(""), [""], "an empty line stays one");
    }
}
