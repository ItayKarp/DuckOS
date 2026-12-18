//! Listening history from other services, reduced to one common record.
//!
//! Each parser takes the text (or bytes) of one export file and returns the
//! plays it holds. Nothing here touches the network or the library; matching
//! plays to tracks happens in [`crate::import`].

pub mod applemusic;
pub mod lastfm;
pub mod listenbrainz;
pub mod spotify;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    Spotify,
    ListenBrainz,
    LastFm,
    AppleMusic,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Spotify => "Spotify",
            Source::ListenBrainz => "ListenBrainz",
            Source::LastFm => "Last.fm",
            Source::AppleMusic => "Music.app",
        }
    }
}

/// How a play ended, as far as the source says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// Known only from a scrobble: it was heard, and that is all that is
    /// known. A skipped play would not have been scrobbled, so this is not
    /// evidence that the track gets finished.
    Scrobbled,
    Finished,
    /// The listener pressed next or previous.
    Skipped,
    /// The listener started something else.
    Replaced,
    /// Paused, quit, or lost the connection: says nothing about the track.
    Stopped,
    Failed,
}

/// One play from a history export.
#[derive(Debug, Clone, PartialEq)]
pub struct Play {
    pub source: Source,
    /// Unix seconds (UTC) when the play started.
    pub start: i64,
    pub artist: String,
    pub title: String,
    /// Empty if the source does not say.
    pub album: String,
    /// How long it was heard. `None` when the source does not say (scrobbles,
    /// and Music.app's play counts).
    pub listened_ms: Option<u32>,
    /// Track length, if the source knows it.
    pub duration_ms: Option<u32>,
    pub ending: Ending,
    /// The listener picked this track, as opposed to it coming up next.
    pub user_started: bool,
    pub shuffle: bool,
    /// Empty if unknown.
    pub isrc: String,
    /// MusicBrainz recording id, empty if unknown.
    pub mb_recording: String,
    /// Genre, if the source has one (only Music.app does). Used when a
    /// stand-in library is built from history.
    pub genre: String,
    /// Release year, 0 if unknown.
    pub year: u16,
}

impl Play {
    /// A scrobble: a play known only to have been heard.
    pub fn scrobble(source: Source, start: i64, artist: &str, title: &str, album: &str) -> Play {
        Play {
            source,
            start,
            artist: artist.trim().to_string(),
            title: title.trim().to_string(),
            album: album.trim().to_string(),
            listened_ms: None,
            duration_ms: None,
            ending: Ending::Scrobbled,
            user_started: false,
            shuffle: false,
            isrc: String::new(),
            mb_recording: String::new(),
            genre: String::new(),
            year: 0,
        }
    }
}

/// Reads every history file of one kind under `path` (a file, or a folder
/// searched recursively). Returns the plays and the number of files read.
pub fn read_path(
    source: Source,
    path: &std::path::Path,
    spread_counts: bool,
) -> Result<(Vec<Play>, usize), String> {
    let mut files = Vec::new();
    collect(source, path, true, &mut files)?;
    files.sort();
    let mut plays = Vec::new();
    for file in &files {
        let context = |e: String| format!("{}: {e}", file.display());
        let parsed = match source {
            Source::AppleMusic => {
                let bytes = std::fs::read(file).map_err(|e| context(e.to_string()))?;
                applemusic::parse(&bytes, spread_counts)
            }
            _ => {
                let text = std::fs::read_to_string(file).map_err(|e| context(e.to_string()))?;
                match source {
                    Source::Spotify => spotify::parse(&text),
                    Source::ListenBrainz => listenbrainz::parse(&text),
                    _ => lastfm::parse(&text),
                }
            }
        };
        plays.extend(parsed.map_err(context)?);
    }
    Ok((plays, files.len()))
}

/// True if a file found while walking a folder belongs to `source`. A file
/// named on the command line is always read, whatever it is called.
fn wanted(source: Source, name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    match source {
        Source::Spotify => {
            lower.ends_with(".json")
                && (lower.contains("streaming_history")
                    || lower.contains("streaminghistory")
                    || lower.contains("endsong"))
                && !lower.contains("video")
        }
        Source::ListenBrainz => lower.ends_with(".jsonl") || lower.ends_with(".json"),
        Source::LastFm => lower.ends_with(".csv"),
        Source::AppleMusic => lower.ends_with(".xml"),
    }
}

fn collect(
    source: Source,
    path: &std::path::Path,
    named: bool,
    out: &mut Vec<std::path::PathBuf>,
) -> Result<(), String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.is_dir() {
        let entries = std::fs::read_dir(path).map_err(|e| format!("{}: {e}", path.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("{}: {e}", path.display()))?;
            collect(source, &entry.path(), false, out)?;
        }
    } else if named
        || path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| wanted(source, n))
    {
        out.push(path.to_path_buf());
    }
    Ok(())
}
