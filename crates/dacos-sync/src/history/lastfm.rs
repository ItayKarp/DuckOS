//! Last.fm scrobbles as CSV.
//!
//! Last.fm has no export of its own; third-party exporters write CSV in a few
//! shapes. Two are understood:
//!
//! * **No header, four columns:** `artist,album,title,01 Apr 2023 12:34`.
//! * **A header row** naming the columns. Recognised names: `artist`;
//!   `album`; `track`, `title`, `name` or `song`; and `uts`, `timestamp`,
//!   `date`, `time` or `utc_time` for the time (Unix seconds or a date).
//!
//! Times are taken as UTC. Scrobbles carry no listening time.

use super::{Play, Source};
use crate::timeutil::parse_timestamp;

/// Splits one CSV record, honouring double quotes and `""` escapes.
fn split(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => fields.push(std::mem::take(&mut field)),
            _ => field.push(c),
        }
    }
    fields.push(field);
    fields
}

/// Splits the text into records; a quoted field may contain line breaks.
fn records(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for line in text.lines() {
        if !current.is_empty() {
            current.push('\n');
        }
        current.push_str(line);
        if current.matches('"').count().is_multiple_of(2) {
            out.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

struct Columns {
    artist: usize,
    album: Option<usize>,
    title: usize,
    time: usize,
}

fn columns_from_header(header: &[String]) -> Option<Columns> {
    let find = |names: &[&str]| {
        header.iter().position(|h| {
            names.contains(
                &h.trim()
                    .trim_start_matches('\u{feff}')
                    .to_ascii_lowercase()
                    .as_str(),
            )
        })
    };
    Some(Columns {
        artist: find(&["artist", "artist_name"])?,
        album: find(&["album", "album_name", "release"]),
        title: find(&["track", "title", "name", "song", "track_name"])?,
        time: find(&["uts", "timestamp", "date", "time", "utc_time", "date_uts"])?,
    })
}

/// Parses one CSV file. Rows whose time cannot be read are skipped.
pub fn parse(text: &str) -> Result<Vec<Play>, String> {
    let records = records(text);
    let Some(first) = records.first().map(|r| split(r)) else {
        return Ok(Vec::new());
    };
    let (columns, skip) = match columns_from_header(&first) {
        Some(columns) => (columns, 1),
        None if first.len() >= 4 && parse_timestamp(&first[3]).is_some() => (
            Columns {
                artist: 0,
                album: Some(1),
                title: 2,
                time: 3,
            },
            0,
        ),
        None => {
            return Err(
                "not a recognised scrobble CSV: expected a header naming artist, track and \
                        time columns, or four columns `artist,album,title,date`"
                    .to_string(),
            );
        }
    };
    let mut plays = Vec::new();
    for record in records.iter().skip(skip) {
        let fields = split(record);
        let get = |ix: usize| fields.get(ix).map_or("", |s| s.trim());
        let (artist, title) = (get(columns.artist), get(columns.title));
        let Some(start) = parse_timestamp(get(columns.time)) else {
            continue;
        };
        if artist.is_empty() || title.is_empty() {
            continue;
        }
        let album = columns.album.map_or("", get);
        plays.push(Play::scrobble(Source::LastFm, start, artist, title, album));
    }
    Ok(plays)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_columns_without_a_header() {
        let csv = "Portishead,Dummy,Roads,01 Apr 2023 12:34\n\"Earth, Wind & Fire\",\"I Am\",\"Boogie \"\"Wonderland\"\"\",02 Apr 2023 08:00\n";
        let plays = parse(csv).unwrap();
        assert_eq!(plays.len(), 2);
        assert_eq!(plays[0].start, 1_680_352_440);
        assert_eq!(plays[0].album, "Dummy");
        assert_eq!(plays[1].artist, "Earth, Wind & Fire");
        assert_eq!(plays[1].title, "Boogie \"Wonderland\"");
        assert_eq!(plays[1].listened_ms, None);
    }

    #[test]
    fn a_header_names_the_columns_in_any_order() {
        let csv = "uts,utc_time,artist,artist_mbid,album,album_mbid,track,track_mbid\n1680352496,\"01 Apr 2023, 12:34\",Portishead,,Dummy,,Roads,\n";
        let plays = parse(csv).unwrap();
        assert_eq!(plays.len(), 1);
        assert_eq!(plays[0].start, 1_680_352_496);
        assert_eq!(
            (plays[0].artist.as_str(), plays[0].title.as_str()),
            ("Portishead", "Roads")
        );
    }

    #[test]
    fn rows_without_a_usable_time_or_name_are_skipped() {
        let csv = "artist,track,date\nPortishead,Roads,not a date\n,Roads,1680352496\nPortishead,Roads,1680352496\n";
        assert_eq!(parse(csv).unwrap().len(), 1);
    }

    #[test]
    fn quoted_fields_may_span_lines() {
        let csv = "artist,track,date\n\"Two\nLines\",Roads,1680352496\n";
        let plays = parse(csv).unwrap();
        assert_eq!(plays[0].artist, "Two\nLines");
    }

    #[test]
    fn unrecognised_files_are_an_error_and_empty_ones_are_not() {
        assert!(parse("a,b\n1,2\n").is_err());
        assert_eq!(parse("").unwrap(), vec![]);
    }
}
