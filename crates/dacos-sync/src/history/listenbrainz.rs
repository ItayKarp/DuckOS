//! ListenBrainz exports: one listen per line (`.jsonl`), or a JSON array of
//! listens. Both use the listen object of the ListenBrainz API:
//!
//! ```json
//! {"listened_at": 1680352496,
//!  "track_metadata": {"artist_name": "…", "track_name": "…", "release_name": "…",
//!                     "additional_info": {"isrc": "…", "duration_ms": 215000, "recording_mbid": "…"},
//!                     "mbid_mapping": {"recording_mbid": "…"}}}
//! ```
//!
//! A listen says the track was heard, not for how long, so these are scrobbles.

use serde::Deserialize;

use super::{Play, Source};

#[derive(Deserialize)]
struct Listen {
    listened_at: Option<i64>,
    track_metadata: Option<Metadata>,
}

#[derive(Deserialize)]
struct Metadata {
    artist_name: Option<String>,
    track_name: Option<String>,
    release_name: Option<String>,
    additional_info: Option<AdditionalInfo>,
    mbid_mapping: Option<Mapping>,
}

#[derive(Deserialize)]
struct AdditionalInfo {
    isrc: Option<String>,
    duration_ms: Option<f64>,
    /// Seconds.
    duration: Option<f64>,
    recording_mbid: Option<String>,
}

#[derive(Deserialize)]
struct Mapping {
    recording_mbid: Option<String>,
}

fn play(listen: Listen) -> Option<Play> {
    let meta = listen.track_metadata?;
    let mut play = Play::scrobble(
        Source::ListenBrainz,
        listen.listened_at?,
        meta.artist_name.as_deref()?,
        meta.track_name.as_deref()?,
        meta.release_name.as_deref().unwrap_or(""),
    );
    let info = meta.additional_info;
    play.duration_ms = info
        .as_ref()
        .and_then(|i| i.duration_ms.or(i.duration.map(|s| s * 1000.0)))
        .filter(|&ms| ms > 0.0)
        .map(|ms| ms as u32);
    play.isrc = info
        .as_ref()
        .and_then(|i| i.isrc.clone())
        .unwrap_or_default();
    // The mapping is MusicBrainz's own match; the client-supplied id comes second.
    play.mb_recording = meta
        .mbid_mapping
        .and_then(|m| m.recording_mbid)
        .or(info.and_then(|i| i.recording_mbid))
        .unwrap_or_default();
    Some(play)
}

/// Parses one export file. Lines or entries that are not listens are skipped.
pub fn parse(text: &str) -> Result<Vec<Play>, String> {
    let trimmed = text.trim_start();
    if trimmed.starts_with('[') {
        let listens: Vec<Listen> =
            serde_json::from_str(trimmed).map_err(|e| format!("not a ListenBrainz export: {e}"))?;
        return Ok(listens.into_iter().filter_map(play).collect());
    }
    let mut plays = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let listen: Listen = serde_json::from_str(line)
            .map_err(|e| format!("line {}: not a ListenBrainz listen: {e}", n + 1))?;
        plays.extend(play(listen));
    }
    Ok(plays)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE_1: &str = r#"{"listened_at":1680352496,"track_metadata":{"artist_name":"Portishead","track_name":"Roads","release_name":"Dummy","additional_info":{"isrc":"GBAAA9400001","duration_ms":305000,"recording_mbid":"client-id"},"mbid_mapping":{"recording_mbid":"mapped-id"}}}"#;
    const LINE_2: &str = r#"{"listened_at":1680352800,"track_metadata":{"artist_name":"Massive Attack","track_name":"Teardrop","additional_info":{"duration":330}}}"#;

    #[test]
    fn json_lines() {
        let plays = parse(&format!("{LINE_1}\n\n{LINE_2}\n")).unwrap();
        assert_eq!(plays.len(), 2);
        assert_eq!(plays[0].start, 1_680_352_496);
        assert_eq!(plays[0].album, "Dummy");
        assert_eq!(plays[0].isrc, "GBAAA9400001");
        assert_eq!(
            plays[0].mb_recording, "mapped-id",
            "MusicBrainz's mapping wins"
        );
        assert_eq!(plays[0].duration_ms, Some(305_000));
        assert_eq!(plays[0].listened_ms, None, "a listen does not say how long");
        assert_eq!(plays[1].duration_ms, Some(330_000), "seconds are converted");
        assert_eq!(plays[1].mb_recording, "");
    }

    #[test]
    fn json_array() {
        let plays = parse(&format!("[{LINE_1},{LINE_2}]")).unwrap();
        assert_eq!(plays.len(), 2);
        assert_eq!(plays[1].title, "Teardrop");
    }

    #[test]
    fn incomplete_listens_are_skipped_and_garbage_is_an_error() {
        let plays = parse(r#"{"listened_at":1,"track_metadata":{"artist_name":"X"}}"#).unwrap();
        assert!(plays.is_empty());
        assert!(parse("not json").unwrap_err().contains("line 1"));
    }
}
