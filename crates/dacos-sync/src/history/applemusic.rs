//! Music.app's `Library.xml` (File → Library → Export Library…).
//!
//! The library file has no per-play history, only totals: a play count with
//! the date of the last play, and a skip count with the date of the last
//! skip. By default each becomes **one** play at that date, which records
//! *that* a track was heard but not how often.
//!
//! With `spread_counts`, the counts are turned into that many plays spaced
//! evenly between the date the track was added and the last play. That keeps
//! "played 200 times" different from "played once", at the price of inventing
//! the timestamps: it assumes steady listening over the time the track was
//! owned. Use it only if this file is the main source of history.

use std::io::Cursor;
use std::time::{SystemTime, UNIX_EPOCH};

use plist::Value;

use super::{Ending, Play, Source};

/// Most plays one track's count is expanded to.
const MAX_SPREAD: u64 = 200;
/// How long a skipped track is assumed to have played.
const SKIP_LISTENED_MS: u32 = 5_000;
const YEAR: i64 = 365 * 86_400;

fn unix(value: Option<&Value>) -> Option<i64> {
    let time: SystemTime = value?.as_date()?.into();
    Some(time.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64)
}

/// `count` times ending at `last`, evenly spaced from `first`.
fn spread(first: i64, last: i64, count: u64) -> Vec<i64> {
    let first = if first < last { first } else { last - YEAR };
    (1..=count as i64)
        .map(|i| first + (last - first) * i / count as i64)
        .collect()
}

pub fn parse(bytes: &[u8], spread_counts: bool) -> Result<Vec<Play>, String> {
    let root =
        Value::from_reader(Cursor::new(bytes)).map_err(|e| format!("not a property list: {e}"))?;
    let tracks = root
        .as_dictionary()
        .and_then(|d| d.get("Tracks"))
        .and_then(Value::as_dictionary)
        .ok_or("no `Tracks` section: is this Music.app's Library.xml?")?;

    let mut plays = Vec::new();
    for track in tracks.values().filter_map(Value::as_dictionary) {
        let text = |key: &str| {
            track
                .get(key)
                .and_then(Value::as_string)
                .unwrap_or("")
                .trim()
        };
        let number = |key: &str| {
            track
                .get(key)
                .and_then(Value::as_unsigned_integer)
                .unwrap_or(0)
        };
        let flag = |key: &str| track.get(key).and_then(Value::as_boolean).unwrap_or(false);
        let (title, artist) = (text("Name"), text("Artist"));
        if title.is_empty()
            || artist.is_empty()
            || flag("Podcast")
            || flag("Movie")
            || flag("TV Show")
            || flag("Has Video")
        {
            continue;
        }
        let duration_ms =
            Some(number("Total Time").min(u64::from(u32::MAX)) as u32).filter(|&ms| ms > 0);
        let added = unix(track.get("Date Added"));
        let template = Play {
            duration_ms,
            genre: text("Genre").to_string(),
            year: number("Year").min(u64::from(u16::MAX)) as u16,
            ..Play::scrobble(Source::AppleMusic, 0, artist, title, text("Album"))
        };

        let mut emit = |count: u64, last: Option<i64>, skipped: bool| {
            let (Some(last), true) = (last, count > 0) else {
                return;
            };
            let times = if spread_counts {
                spread(added.unwrap_or(last - YEAR), last, count.min(MAX_SPREAD))
            } else {
                vec![last]
            };
            for end in times {
                let listened = if skipped {
                    SKIP_LISTENED_MS
                } else {
                    duration_ms.unwrap_or(0)
                };
                plays.push(Play {
                    // The dates are when playback ended.
                    start: end - i64::from(listened / 1000),
                    listened_ms: if skipped {
                        Some(SKIP_LISTENED_MS)
                    } else {
                        None
                    },
                    ending: if skipped {
                        Ending::Skipped
                    } else {
                        Ending::Finished
                    },
                    ..template.clone()
                });
            }
        };
        emit(
            number("Play Count"),
            unix(track.get("Play Date UTC")),
            false,
        );
        emit(number("Skip Count"), unix(track.get("Skip Date")), true);
    }
    plays.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| a.title.cmp(&b.title)));
    Ok(plays)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIBRARY: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Major Version</key><integer>1</integer>
  <key>Tracks</key>
  <dict>
    <key>101</key>
    <dict>
      <key>Track ID</key><integer>101</integer>
      <key>Name</key><string>Roads</string>
      <key>Artist</key><string>Portishead</string>
      <key>Album</key><string>Dummy</string>
      <key>Genre</key><string>Trip Hop</string>
      <key>Year</key><integer>1994</integer>
      <key>Total Time</key><integer>305000</integer>
      <key>Date Added</key><date>2023-01-01T00:00:00Z</date>
      <key>Play Count</key><integer>4</integer>
      <key>Play Date UTC</key><date>2023-04-01T12:34:56Z</date>
      <key>Skip Count</key><integer>1</integer>
      <key>Skip Date</key><date>2023-03-01T08:00:00Z</date>
    </dict>
    <key>102</key>
    <dict>
      <key>Name</key><string>Never Played &amp; Unloved</string>
      <key>Artist</key><string>Someone</string>
      <key>Total Time</key><integer>200000</integer>
    </dict>
    <key>103</key>
    <dict>
      <key>Name</key><string>An Episode</string>
      <key>Artist</key><string>A Show</string>
      <key>Podcast</key><true/>
      <key>Play Count</key><integer>3</integer>
      <key>Play Date UTC</key><date>2023-04-01T12:34:56Z</date>
    </dict>
  </dict>
</dict>
</plist>"#;

    #[test]
    fn by_default_each_count_is_one_play_at_its_date() {
        let plays = parse(LIBRARY.as_bytes(), false).unwrap();
        assert_eq!(
            plays.len(),
            2,
            "one play and one skip; unplayed tracks and podcasts are left out"
        );

        let skip = &plays[0];
        assert_eq!(skip.ending, Ending::Skipped);
        assert_eq!(skip.listened_ms, Some(5_000));

        let play = &plays[1];
        assert_eq!(
            (
                play.artist.as_str(),
                play.title.as_str(),
                play.album.as_str()
            ),
            ("Portishead", "Roads", "Dummy")
        );
        assert_eq!(play.ending, Ending::Finished);
        assert_eq!(play.listened_ms, None);
        assert_eq!(play.duration_ms, Some(305_000));
        assert_eq!(
            play.start,
            1_680_352_496 - 305,
            "the date is when it finished"
        );
        assert_eq!((play.genre.as_str(), play.year), ("Trip Hop", 1994));
    }

    #[test]
    fn spreading_turns_a_count_into_that_many_plays() {
        let plays = parse(LIBRARY.as_bytes(), true).unwrap();
        let finished: Vec<&Play> = plays
            .iter()
            .filter(|p| p.ending == Ending::Finished)
            .collect();
        assert_eq!(finished.len(), 4);
        let added = crate::timeutil::parse_iso8601("2023-01-01T00:00:00Z").unwrap();
        assert!(finished.iter().all(|p| p.start > added));
        assert_eq!(
            finished[3].start,
            1_680_352_496 - 305,
            "the last one is the real last play"
        );
        let gaps: Vec<i64> = finished
            .windows(2)
            .map(|w| w[1].start - w[0].start)
            .collect();
        assert!(
            gaps.iter().all(|&g| (g - gaps[0]).abs() <= 1),
            "evenly spaced: {gaps:?}"
        );
    }

    #[test]
    fn other_files_are_rejected() {
        assert!(parse(b"hello", false).is_err());
        let no_tracks = r#"<?xml version="1.0"?><plist version="1.0"><dict><key>X</key><integer>1</integer></dict></plist>"#;
        assert!(
            parse(no_tracks.as_bytes(), false)
                .unwrap_err()
                .contains("Tracks")
        );
    }

    #[test]
    fn spread_is_capped_and_handles_a_missing_added_date() {
        assert_eq!(spread(100, 200, 4), vec![125, 150, 175, 200]);
        let times = spread(500, 200, 2);
        assert_eq!(times.last(), Some(&200));
        assert!(times[0] < 200);
    }
}
