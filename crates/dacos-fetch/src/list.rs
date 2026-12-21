//! The queue as it is kept in `.dacos/downloads`, a line a song:
//!
//! ```text
//! #dacos-downloads
//! source  song  title  artist  seconds  size  kind  trouble
//! ```
//!
//! How much of a song there is already is not in it: the file in `incoming`
//! says so.

use crate::queue::{Item, Stage};
use crate::source::{Key, Song, Trouble};

const HEAD: &str = "#dacos-downloads\nsource\tsong\ttitle\tartist\tseconds\tsize\tkind\ttrouble\n";

fn clean(field: &str) -> String {
    field.replace(['\t', '\n', '\r'], " ")
}

pub fn to_text(items: &[Item]) -> String {
    let mut out = String::from(HEAD);
    for item in items {
        let s = &item.song;
        let trouble = match &item.stage {
            Stage::Failed(trouble) => trouble.word(),
            Stage::Waiting | Stage::Fetching(_) => String::new(),
        };
        let fields = [
            clean(&s.key.source),
            clean(&s.key.song),
            clean(&s.title),
            clean(&s.artist),
            s.seconds.to_string(),
            s.size.to_string(),
            clean(&s.kind),
            trouble,
        ];
        out.push_str(&fields.join("\t"));
        out.push('\n');
    }
    out
}

/// What cannot be understood is left out.
pub fn parse(text: &str) -> Vec<Item> {
    let item = |line: &str| {
        let f: Vec<&str> = line.split('\t').collect();
        let [source, song, title, artist, seconds, size, kind, trouble] = f[..] else {
            return None;
        };
        Some(Item {
            song: Song {
                key: Key {
                    source: source.into(),
                    song: song.into(),
                },
                title: title.into(),
                artist: artist.into(),
                seconds: seconds.parse().ok()?,
                size: size.parse().ok()?,
                kind: kind.into(),
            },
            stage: Trouble::from_word(trouble).map_or(Stage::Waiting, Stage::Failed),
        })
    };
    text.lines().filter_map(item).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_queue_is_read_back_as_it_was_kept() {
        let item = |song: &str, stage| Item {
            song: Song {
                key: Key {
                    source: "made-up".into(),
                    song: song.into(),
                },
                title: "שיר".into(),
                artist: String::new(),
                seconds: 200,
                size: 3_000_000_000,
                kind: "flac".into(),
            },
            stage,
        };
        let failed = [
            Trouble::NoRoom(12),
            Trouble::Card,
            Trouble::Gone,
            Trouble::Protected,
            Trouble::CannotPlay,
            Trouble::Damaged,
        ];
        let mut items: Vec<Item> = failed
            .into_iter()
            .map(|t| item("x", Stage::Failed(t)))
            .collect();
        items.push(item("y", Stage::Waiting));
        assert_eq!(parse(&to_text(&items)), items);
        // One on its way waits at the next start.
        let on_its_way = to_text(&[item("z", Stage::Fetching(40))]);
        assert_eq!(parse(&on_its_way), [item("z", Stage::Waiting)]);
        assert_eq!(parse("rubbish\n\tmore\n"), []);
    }
}
