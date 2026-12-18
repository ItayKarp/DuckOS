//! Making two spellings of the same name compare equal.
//!
//! Streaming services and file tags rarely agree letter for letter:
//! "Björk" / "Bjork", "Song (Remastered 2011)" / "Song", "A feat. B" / "A".
//! Two levels of normalisation are used, strict first.

/// Folds the accented Latin letters that appear in artist and track names.
fn fold(c: char) -> &'static str {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'ç' | 'ć' | 'č' | 'ĉ' | 'ċ' => "c",
        'ď' | 'đ' | 'ð' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ğ' | 'ĝ' | 'ġ' | 'ģ' => "g",
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'ł' | 'ľ' | 'ĺ' | 'ļ' => "l",
        'ñ' | 'ń' | 'ň' | 'ņ' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'ŕ' | 'ř' | 'ŗ' => "r",
        'ś' | 'š' | 'ş' | 'ŝ' | 'ș' => "s",
        'ť' | 'ţ' | 'ț' => "t",
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        'ß' => "ss",
        'æ' => "ae",
        'œ' => "oe",
        'þ' => "th",
        _ => "",
    }
}

/// Strict form: lower case, accents folded, `&` as "and", punctuation dropped,
/// runs of spaces collapsed. Letters of other scripts are kept as they are.
pub fn strict(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut gap = false;
    for c in text.chars().flat_map(char::to_lowercase) {
        let mut buf = [0u8; 4];
        let folded = fold(c);
        let piece: &str = if !folded.is_empty() {
            folded
        } else if c == '&' {
            gap = true;
            "and"
        } else if c.is_alphanumeric() {
            c.encode_utf8(&mut buf)
        } else if matches!(c, '\'' | '’' | '.') {
            // Dropped without leaving a gap: "don't" = "dont", "R.E.M." = "rem".
            continue;
        } else {
            gap = true;
            continue;
        };
        if gap && !out.is_empty() {
            out.push(' ');
        }
        gap = c == '&';
        out.push_str(piece);
    }
    out
}

/// Words that mark a suffix describing the edition rather than the song.
const EDITION_WORDS: [&str; 14] = [
    "remaster",
    "remastered",
    "version",
    "edit",
    "mono",
    "stereo",
    "live",
    "bonus",
    "deluxe",
    "single",
    "demo",
    "explicit",
    "anniversary",
    "mix",
];

fn is_edition_note(note: &str) -> bool {
    let note = strict(note);
    note.starts_with("feat")
        || note.starts_with("with ")
        || note.split(' ').any(|w| EDITION_WORDS.contains(&w))
}

/// Loose form: the strict form after removing what usually differs between
/// sources: bracketed edition notes, "feat. X", and " - Remastered 2011".
pub fn loose(text: &str) -> String {
    // Drop bracketed notes that describe an edition or a guest.
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find(['(', '[']) {
        let close_char = if rest[open..].starts_with('(') {
            ')'
        } else {
            ']'
        };
        let Some(close) = rest[open..].find(close_char) else {
            break;
        };
        kept.push_str(&rest[..open]);
        let note = &rest[open + 1..open + close];
        if !is_edition_note(note) {
            kept.push_str(&rest[open..=open + close]);
        }
        rest = &rest[open + close + 1..];
    }
    kept.push_str(rest);

    // Drop a trailing " - Remastered 2011" style note.
    if let Some(dash) = kept.rfind(" - ")
        && is_edition_note(&kept[dash + 3..])
    {
        kept.truncate(dash);
    }

    // Drop "feat. X" to the end.
    // ASCII lower-casing keeps byte positions aligned with `kept`.
    let lower = kept.to_ascii_lowercase();
    for marker in [" feat. ", " feat ", " ft. ", " featuring "] {
        if let Some(at) = lower.find(marker) {
            kept.truncate(at);
            break;
        }
    }
    strict(&kept)
}

/// Similarity of two strings in 0.0..=1.0: one minus the edit distance as a
/// share of the longer string.
pub fn similarity(a: &str, b: &str) -> f32 {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let longest = a.len().max(b.len());
    if longest == 0 {
        return 1.0;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, &ca) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let substitute = diagonal + usize::from(ca != cb);
            diagonal = row[j + 1];
            row[j + 1] = substitute.min(row[j] + 1).min(row[j + 1] + 1);
        }
    }
    1.0 - row[b.len()] as f32 / longest as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_folds_case_accents_and_punctuation() {
        assert_eq!(strict("Björk"), "bjork");
        assert_eq!(strict("Sigur Rós"), "sigur ros");
        assert_eq!(strict("  The   Beatles "), "the beatles");
        assert_eq!(strict("Simon & Garfunkel"), "simon and garfunkel");
        assert_eq!(strict("Don't Stop"), "dont stop");
        assert_eq!(strict("R.E.M."), "rem");
        assert_eq!(strict("AC/DC"), "ac dc");
        assert_eq!(strict("Straße"), "strasse");
    }

    #[test]
    fn strict_keeps_other_scripts() {
        assert_eq!(strict("אריק איינשטיין"), "אריק איינשטיין");
        assert_eq!(strict("Кино"), "кино");
        assert_eq!(strict("坂本龍一"), "坂本龍一");
    }

    #[test]
    fn loose_drops_edition_notes_and_guests() {
        assert_eq!(loose("Heroes - 2017 Remaster"), "heroes");
        assert_eq!(loose("Song 2 (Remastered 2012)"), "song 2");
        assert_eq!(loose("Paranoid Android [Live]"), "paranoid android");
        assert_eq!(loose("Glory Box (feat. Someone)"), "glory box");
        assert_eq!(loose("Teardrop feat. Elizabeth Fraser"), "teardrop");
        assert_eq!(loose("So What - Mono Version"), "so what");
    }

    #[test]
    fn loose_keeps_brackets_that_are_part_of_the_title() {
        assert_eq!(loose("(Don't Fear) The Reaper"), "dont fear the reaper");
        assert_eq!(loose("Hurt (Quiet)"), "hurt quiet");
        assert_eq!(loose("Song - Part Two"), "song part two");
    }

    #[test]
    fn similarity_is_edit_distance_as_a_share() {
        assert_eq!(similarity("teardrop", "teardrop"), 1.0);
        assert_eq!(similarity("", ""), 1.0);
        assert!((similarity("teardrop", "teardrops") - 8.0 / 9.0).abs() < 1e-6);
        assert!(similarity("angel", "karmacoma") < 0.3);
    }
}
