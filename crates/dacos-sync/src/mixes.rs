//! Today's mixes as text, with the reason for every track.
//!
//! The same daily job the simulator and the player run; this prints what it
//! made, for reading in a terminal.

use std::fmt::Write;

use dacos_daily::Today;
use dacos_daily::date::format_day;
use dacos_daily::view::reason_text;
use dacos_rec::Pool;

use crate::libindex::LibIndex;

/// `how` says where the mixes came from ("built now", "loaded from …").
pub fn to_text(index: &LibIndex, today: &Today, how: &str, now: u32, utc_offset_s: i32) -> String {
    let mut out = String::new();
    let kind = if today.cold { "Library Mixes" } else { "Mixes" };
    let _ = writeln!(out, "{kind} for {}  ({how})", format_day(today.day));
    if today.cold {
        let _ = writeln!(
            out,
            "There is too little listening history to go on, so these draw on the whole library."
        );
    }
    if today.mixes.is_empty() {
        let _ = writeln!(
            out,
            "\nNo mixes: the library has nothing to build them from."
        );
    }
    let title_of = |id: u32| index.track(id).map(|t| t.title.clone());
    for mix in &today.mixes {
        let count = |pool: Pool| mix.picks.iter().filter(|p| p.pool == pool).count();
        let _ = writeln!(out, "\n{}. {}", u32::from(mix.slot) + 1, mix.title);
        if !mix.subtitle.is_empty() {
            let _ = writeln!(out, "   {}", mix.subtitle);
        }
        let _ = writeln!(
            out,
            "   {} tracks: {} familiar, {} rediscovered, {} new to you, {} other",
            mix.picks.len(),
            count(Pool::Familiar),
            count(Pool::Rediscover),
            count(Pool::Unheard),
            count(Pool::Filler)
        );
        for (n, pick) in mix.picks.iter().enumerate() {
            let (title, artist) = index
                .track(pick.track)
                .map_or(("(not in the library)", ""), |t| {
                    (t.title.as_str(), t.artist.as_str())
                });
            let reason = reason_text(pick.why, title_of, now, utc_offset_s);
            let line = format!("{title} — {artist}");
            let _ = writeln!(out, "  {:>3}  {:<52}  {reason}", n + 1, clip(&line, 52));
        }
    }
    out
}

/// Shortens to `width` characters, ending in "…" if anything was cut.
fn clip(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(width - 1).collect();
    cut.push('…');
    cut
}

#[cfg(test)]
mod tests {
    use super::*;
    use dacos_daily::date::DAY;
    use dacos_daily::{Params, build, demo};

    #[test]
    fn prints_every_mix_with_its_pools_and_a_reason_per_track() {
        let index = demo::library();
        let now = 20_805 * DAY + 12 * 3600;
        let events = demo::history(&index, now);
        let today = build(&index, &events, None, now, 0, &Params::default());
        let text = to_text(&index, &today, "built now", now, 0);

        assert!(
            text.starts_with("Mixes for 2026-12-18  (built now)\n"),
            "{}",
            &text[..60]
        );
        for mix in &today.mixes {
            assert!(text.contains(&format!("\n{}. {}\n", mix.slot + 1, mix.title)));
        }
        let track_lines = text.lines().filter(|l| l.contains(" — ")).count();
        let picks: usize = today.mixes.iter().map(|m| m.picks.len()).sum();
        assert_eq!(track_lines, picks);
        for reason in [
            "On repeat lately",
            "Not played since",
            "New · artist you play",
            "New · like ",
        ] {
            assert!(text.contains(reason), "{reason}");
        }
        assert!(
            text.lines().all(|l| l.chars().count() <= 100),
            "lines stay narrow"
        );
    }

    #[test]
    fn says_so_when_the_mixes_are_library_mixes_or_absent() {
        let index = demo::library();
        let now = 20_805 * DAY;
        let cold = build(&index, &[], None, now, 0, &Params::default());
        let text = to_text(&index, &cold, "built now", now, 0);
        assert!(text.starts_with("Library Mixes for "));
        assert!(text.contains("too little listening history"));

        let empty = build(
            &LibIndex::new(Vec::new()),
            &[],
            None,
            now,
            0,
            &Params::default(),
        );
        assert!(to_text(&index, &empty, "built now", now, 0).contains("No mixes"));
    }

    #[test]
    fn long_lines_are_clipped_on_characters_not_bytes() {
        assert_eq!(clip("short", 10), "short");
        assert_eq!(clip("Jóga — Björk and friends", 10), "Jóga — Bj…");
    }
}
