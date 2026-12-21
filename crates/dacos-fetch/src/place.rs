//! Where a song goes on the card: `Artists/<album artist>/<album>/<number> -
//! <title>.<ending>` (docs/software-architecture.md §13.1).
//!
//! The names come from strangers, so nothing in them may lead anywhere else.

use std::path::{Path, PathBuf};

use dacos_library::tags::Tags;

/// The longest a name may be, in bytes. A card allows 255 letters and a Mac
/// 255 bytes; this leaves room for the number and the ending.
const MOST: usize = 180;

/// `name` as one part of a path, or `other` if nothing of it is left.
pub fn safe(name: &str, other: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        let c = match c {
            '"' | '*' | '/' | ':' | '<' | '>' | '?' | '\\' | '|' => '-',
            c if c.is_control() => continue,
            c => c,
        };
        if out.len() + c.len_utf8() > MOST {
            break;
        }
        out.push(c);
    }
    // A dot in front hides it (and ".." leads out); one at the end is lost
    // on some systems, as a space is.
    let edge = |c: char| c == '.' || c.is_whitespace();
    match out.trim_matches(edge) {
        "" => other.to_string(),
        name => name.to_string(),
    }
}

/// The folder of the album, and the file's name without what follows if it
/// is taken. `tags` are complete: what the file lacks is filled in.
pub fn of(tags: &Tags, kind: &str) -> (PathBuf, String) {
    let artist = if tags.album_artist.is_empty() {
        &tags.artist
    } else {
        &tags.album_artist
    };
    let folder = Path::new("Artists")
        .join(safe(artist, "Unknown Artist"))
        .join(safe(&tags.album, "Unknown Album"));
    let title = safe(&tags.title, "Unknown Title");
    let name = match tags.track {
        0 => title,
        n => format!("{n:02} - {title}"),
    };
    (folder, format!("{name}.{kind}"))
}

/// A path in `folder` for `name` where there is nothing yet.
pub fn free(folder: &Path, name: &str) -> PathBuf {
    let path = folder.join(name);
    // Also a link that leads nowhere is something.
    let taken = |path: &Path| std::fs::symlink_metadata(path).is_ok();
    if !taken(&path) {
        return path;
    }
    let (stem, kind) = name.rsplit_once('.').unwrap_or((name, ""));
    (2..)
        .map(|n| folder.join(format!("{stem} ({n}).{kind}")))
        .find(|path| !taken(path))
        .expect("there are enough numbers")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_name_leads_out_of_its_folder() {
        for (name, is) in [
            ("AC/DC", "AC-DC"),
            ("..", "Other"),
            ("../../etc/passwd", "-..-etc-passwd"),
            (".hidden", "hidden"),
            ("What?", "What-"),
            ("Vol. 1...", "Vol. 1"),
            (" a\tb\nc\0 ", "abc"),
            ("", "Other"),
            (" . ", "Other"),
            ("שלום עולם", "שלום עולם"),
            ("C:\\Music", "C--Music"),
        ] {
            assert_eq!(safe(name, "Other"), is, "{name:?}");
        }
        for long in ["x".repeat(300), "ש".repeat(300), "🎵".repeat(300)] {
            let name = safe(&long, "Other");
            assert!(
                name.len() <= MOST && name.len() > MOST - 4,
                "{}",
                name.len()
            );
            assert!(long.starts_with(&name));
        }
    }

    #[test]
    fn a_song_goes_with_its_album() {
        let tags = Tags {
            artist: "Guest & Host".into(),
            album_artist: "Host".into(),
            album: "One: Two".into(),
            title: "Song".into(),
            track: 3,
            ..Tags::default()
        };
        let (folder, name) = of(&tags, "flac");
        assert_eq!(folder, Path::new("Artists/Host/One- Two"));
        assert_eq!(name, "03 - Song.flac");
        let (folder, name) = of(&Tags::default(), "mp3");
        assert_eq!(folder, Path::new("Artists/Unknown Artist/Unknown Album"));
        assert_eq!(name, "Unknown Title.mp3");
    }
}
