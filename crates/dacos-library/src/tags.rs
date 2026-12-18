//! Reading one audio file's tags.

use std::path::Path;

use lofty::prelude::*;

/// File extensions the scanner looks at. Anything else is not opened.
pub const AUDIO_EXTENSIONS: [&str; 15] = [
    "flac", "mp3", "m4a", "m4b", "aac", "ogg", "oga", "opus", "spx", "wav", "aif", "aiff", "wv",
    "ape", "mpc",
];

/// What a file's tags say. Empty strings and zeros mean "not tagged".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tags {
    pub artist: String,
    pub album_artist: String,
    pub album: String,
    pub title: String,
    pub disc: u16,
    pub track: u16,
    pub duration_s: u16,
    pub year: u16,
    pub genres: Vec<String>,
    pub isrc: String,
    pub mb_recording: String,
}

pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// The first four-digit year in a date string such as `1997-09-22`.
fn year_of(text: &str) -> u16 {
    let digits: String = text
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    if digits.len() == 4 {
        digits.parse().unwrap_or(0)
    } else {
        0
    }
}

/// Genre tags are sometimes one value holding several genres.
fn split_genres<'a>(values: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut genres: Vec<String> = Vec::new();
    for value in values {
        for genre in value
            .split([';', '\0'])
            .map(str::trim)
            .filter(|g| !g.is_empty())
        {
            if !genres.iter().any(|g| g.eq_ignore_ascii_case(genre)) {
                genres.push(genre.to_string());
            }
        }
    }
    genres
}

/// Reads the tags and length of the file at `path`.
///
/// A file with no tags at all is not an error: it comes back with empty
/// fields and its length.
pub fn read(path: &Path) -> Result<Tags, String> {
    let file = lofty::read_from_path(path).map_err(|e| e.to_string())?;
    let seconds = file.properties().duration().as_secs_f64().round();
    let mut tags = Tags {
        duration_s: seconds.min(f64::from(u16::MAX)) as u16,
        ..Tags::default()
    };
    let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) else {
        return Ok(tags);
    };
    let text = |key: ItemKey| tag.get_string(key).unwrap_or("").trim().to_string();
    let small = |n: Option<u32>| n.unwrap_or(0).min(u32::from(u16::MAX)) as u16;

    tags.artist = tag.artist().map_or(String::new(), |s| s.trim().to_string());
    tags.album_artist = text(ItemKey::AlbumArtist);
    tags.album = tag.album().map_or(String::new(), |s| s.trim().to_string());
    tags.title = tag.title().map_or(String::new(), |s| s.trim().to_string());
    tags.disc = small(tag.disk());
    tags.track = small(tag.track());
    tags.genres = split_genres(tag.get_strings(ItemKey::Genre));
    tags.isrc = text(ItemKey::Isrc);
    tags.mb_recording = text(ItemKey::MusicBrainzRecordingId);
    tags.year = [
        year_of(&text(ItemKey::Year)),
        tag.date().map_or(0, |d| d.year),
        year_of(&text(ItemKey::RecordingDate)),
        year_of(&text(ItemKey::OriginalReleaseDate)),
    ]
    .into_iter()
    .find(|&y| y != 0)
    .unwrap_or(0);
    Ok(tags)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_files_are_recognised_by_extension() {
        assert!(is_audio(Path::new("a/b/Song.FLAC")));
        assert!(is_audio(Path::new("song.m4a")));
        assert!(!is_audio(Path::new("cover.jpg")));
        assert!(!is_audio(Path::new("flac")));
        assert!(!is_audio(Path::new("notes.txt")));
    }

    #[test]
    fn years_come_from_the_start_of_a_date() {
        assert_eq!(year_of("1997"), 1997);
        assert_eq!(year_of("1997-09-22"), 1997);
        assert_eq!(year_of(" 2011-01 "), 2011);
        assert_eq!(year_of("97"), 0);
        assert_eq!(year_of("September 1997"), 0);
        assert_eq!(year_of(""), 0);
    }

    #[test]
    fn genres_are_split_and_deduplicated() {
        let got = split_genres(["Trip Hop; Electronic", "electronic", " ", "R&B/Soul"].into_iter());
        assert_eq!(
            got,
            ["Trip Hop", "Electronic", "R&B/Soul"],
            "a slash is part of a genre's name"
        );
    }
}
