//! Spotify's "Extended streaming history" (`Streaming_History_Audio_*.json`,
//! formerly `endsong_*.json`), and the shorter account-data format
//! (`StreamingHistory*.json`).
//!
//! The extended format is the richest source there is: it records how long
//! each stream lasted and why it started and ended. Its `ts` is the moment the
//! stream *stopped*, so the start is `ts − ms_played`.

use serde::Deserialize;

use super::{Ending, Play, Source};
use crate::timeutil::parse_iso8601;

#[derive(Deserialize)]
struct Row {
    // Extended streaming history.
    ts: Option<String>,
    ms_played: Option<u64>,
    master_metadata_track_name: Option<String>,
    master_metadata_album_artist_name: Option<String>,
    master_metadata_album_album_name: Option<String>,
    reason_start: Option<String>,
    reason_end: Option<String>,
    shuffle: Option<bool>,
    skipped: Option<bool>,
    // Account-data ("basic") streaming history.
    #[serde(rename = "endTime")]
    end_time: Option<String>,
    #[serde(rename = "artistName")]
    artist_name: Option<String>,
    #[serde(rename = "trackName")]
    track_name: Option<String>,
    #[serde(rename = "msPlayed")]
    ms_played_basic: Option<u64>,
}

fn ending(reason_end: Option<&str>, skipped: Option<bool>) -> Ending {
    match reason_end {
        Some("trackdone") => Ending::Finished,
        Some("fwdbtn" | "backbtn") => Ending::Skipped,
        // The listener tapped another track or pressed play on something else.
        Some("clickrow" | "playbtn") => Ending::Replaced,
        Some("trackerror") => Ending::Failed,
        Some(
            "endplay"
            | "logout"
            | "remote"
            | "appload"
            | "unexpected-exit"
            | "unexpected-exit-while-paused",
        ) => Ending::Stopped,
        _ if skipped == Some(true) => Ending::Skipped,
        _ => Ending::Stopped,
    }
}

/// Parses one history file. Podcast episodes and rows without a track name
/// are left out.
pub fn parse(json: &str) -> Result<Vec<Play>, String> {
    let rows: Vec<Row> =
        serde_json::from_str(json).map_err(|e| format!("not Spotify history JSON: {e}"))?;
    let mut plays = Vec::with_capacity(rows.len());
    for row in rows {
        if let (Some(ts), Some(title), Some(artist)) = (
            row.ts.as_deref(),
            row.master_metadata_track_name.as_deref(),
            row.master_metadata_album_artist_name.as_deref(),
        ) {
            let Some(end) = parse_iso8601(ts) else {
                continue;
            };
            let ms = row.ms_played.unwrap_or(0).min(u64::from(u32::MAX)) as u32;
            plays.push(Play {
                source: Source::Spotify,
                start: end - i64::from(ms / 1000),
                artist: artist.trim().to_string(),
                title: title.trim().to_string(),
                album: row
                    .master_metadata_album_album_name
                    .unwrap_or_default()
                    .trim()
                    .to_string(),
                listened_ms: Some(ms),
                duration_ms: None,
                ending: ending(row.reason_end.as_deref(), row.skipped),
                user_started: matches!(row.reason_start.as_deref(), Some("clickrow" | "playbtn")),
                shuffle: row.shuffle.unwrap_or(false),
                isrc: String::new(),
                mb_recording: String::new(),
                genre: String::new(),
                year: 0,
            });
        } else if let (Some(end_time), Some(title), Some(artist)) = (
            row.end_time.as_deref(),
            row.track_name.as_deref(),
            row.artist_name.as_deref(),
        ) {
            // "2021-01-31 12:34": no seconds.
            let Some(end) = parse_iso8601(&format!("{end_time}:00")) else {
                continue;
            };
            let ms = row.ms_played_basic.unwrap_or(0).min(u64::from(u32::MAX)) as u32;
            plays.push(Play {
                listened_ms: Some(ms),
                // This format does not say why a stream ended.
                ending: Ending::Stopped,
                ..Play::scrobble(
                    Source::Spotify,
                    end - i64::from(ms / 1000),
                    artist,
                    title,
                    "",
                )
            });
        }
    }
    Ok(plays)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXTENDED: &str = r#"[
      {"ts":"2023-04-01T12:34:56Z","platform":"ios","ms_played":215000,"conn_country":"IL",
       "master_metadata_track_name":"Roads","master_metadata_album_artist_name":"Portishead",
       "master_metadata_album_album_name":"Dummy","spotify_track_uri":"spotify:track:abc",
       "episode_name":null,"reason_start":"clickrow","reason_end":"trackdone",
       "shuffle":false,"skipped":false,"offline":false,"incognito_mode":false},
      {"ts":"2023-04-01T12:35:05Z","ms_played":9000,
       "master_metadata_track_name":"Glory Box","master_metadata_album_artist_name":"Portishead",
       "master_metadata_album_album_name":"Dummy","reason_start":"trackdone","reason_end":"fwdbtn",
       "shuffle":true,"skipped":true},
      {"ts":"2023-04-01T13:00:00Z","ms_played":1800000,
       "master_metadata_track_name":null,"master_metadata_album_artist_name":null,
       "episode_name":"A podcast","reason_end":"endplay"},
      {"ts":"2023-04-01T13:05:00Z","ms_played":30000,
       "master_metadata_track_name":"Teardrop","master_metadata_album_artist_name":"Massive Attack",
       "reason_start":"fwdbtn","reason_end":"clickrow","skipped":null}
    ]"#;

    #[test]
    fn extended_history() {
        let plays = parse(EXTENDED).unwrap();
        assert_eq!(plays.len(), 3, "the podcast row is left out");

        let roads = &plays[0];
        assert_eq!(
            (
                roads.artist.as_str(),
                roads.title.as_str(),
                roads.album.as_str()
            ),
            ("Portishead", "Roads", "Dummy")
        );
        assert_eq!(roads.listened_ms, Some(215_000));
        assert_eq!(
            roads.start,
            1_680_352_496 - 215,
            "ts is when the stream stopped"
        );
        assert_eq!(roads.ending, Ending::Finished);
        assert!(roads.user_started && !roads.shuffle);

        let glory = &plays[1];
        assert_eq!(glory.ending, Ending::Skipped);
        assert!(!glory.user_started && glory.shuffle);

        assert_eq!(plays[2].ending, Ending::Replaced);
        assert_eq!(plays[2].album, "");
    }

    #[test]
    fn basic_history() {
        let json = r#"[{"endTime":"2021-01-31 12:34","artistName":"Portishead","trackName":"Roads","msPlayed":120000}]"#;
        let plays = parse(json).unwrap();
        assert_eq!(plays.len(), 1);
        assert_eq!(plays[0].listened_ms, Some(120_000));
        assert_eq!(plays[0].ending, Ending::Stopped);
        assert_eq!(
            plays[0].start,
            parse_iso8601("2021-01-31T12:32:00Z").unwrap()
        );
    }

    #[test]
    fn unknown_end_reasons_fall_back_to_the_skip_flag() {
        assert_eq!(ending(Some("something-new"), Some(true)), Ending::Skipped);
        assert_eq!(ending(Some("something-new"), Some(false)), Ending::Stopped);
        assert_eq!(ending(None, None), Ending::Stopped);
        assert_eq!(ending(Some("trackerror"), Some(true)), Ending::Failed);
    }

    #[test]
    fn other_json_is_rejected() {
        assert!(parse("{\"not\": \"an array\"}").is_err());
        assert_eq!(parse("[]").unwrap(), vec![]);
    }
}
