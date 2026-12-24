//! Today's mixes as saved between runs.
//!
//! The file holds what tomorrow's job needs from today (which albums each
//! slot's cluster held, and what the last few mixes contained) and what the
//! interface shows (titles, the picks in order, why each was picked).
//!
//! Everything refers to tracks by their stable library id. Clusters are sets
//! of albums, and album numbers are not stable when the library changes, so a
//! cluster is saved as one track from each of its albums.
//!
//! ```text
//! #dacos-today v1
//! day <local day number>
//! built <unix seconds>
//! cold <0|1>
//! clustered_on <day>
//! sounds <songs whose sound was known then>
//! inputs <library next_id> <library tracks> <events>
//! rules <number of the rules> <the network of the table of styles> <mark of the corrections>
//! cluster <slot> <track id> <track id> ...
//! left_out <track id> <track id> ...
//! mix <slot> <title> <subtitle>
//! pick <slot> <track id> <F|R|U|X> <familiar | rediscover <unix> | artist | similar <track id> | fits>
//! recent <day> <slot> <track id> <track id> ...
//! ```
//!
//! Fields are separated by tabs; id lists by spaces. Lines of a kind this
//! version does not know are skipped.

use std::path::Path;

use dacos_rec::{Pool, TrackId};
use dacos_ui_model::Adventurousness;

const HEADER: &str = "#dacos-today v1";

/// Why a track is in a mix, in terms that survive a library change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// Played a lot lately.
    Familiar,
    /// Used to be played to the end, and not heard since `last_played`.
    Rediscover { last_played: u32 },
    /// Barely played, by an artist who is played a lot.
    KnownArtist,
    /// Barely played, and close to `seed`, a track that defines this mix.
    SimilarTo { seed: TrackId },
    /// Never played, in a mix that has no played track to compare it with
    /// (a library with no listening history yet).
    New,
    /// Fits the mix; nothing more specific.
    Fits,
    /// Came to the library lately, at this time (Unix seconds).
    Added { added: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedPick {
    pub track: TrackId,
    pub pool: Pool,
    pub why: Why,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedMix {
    pub slot: u8,
    pub title: String,
    pub subtitle: String,
    /// In play order.
    pub picks: Vec<SavedPick>,
}

/// The albums behind one slot, as one track from each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cluster {
    pub slot: u8,
    pub anchors: Vec<TrackId>,
}

/// What a slot's mix held on an earlier day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Past {
    pub day: u32,
    pub slot: u8,
    pub tracks: Vec<TrackId>,
}

/// What the mixes were built from. If these differ, the inputs changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Inputs {
    pub library_next_id: u32,
    pub library_tracks: u32,
    /// Dated events only; see [`crate::job::inputs_of`].
    pub events: u64,
    /// How new they were asked to be.
    pub adventurousness: Adventurousness,
    /// The rules they were made by ([`crate::job::RULES`]), and the network
    /// whose table of styles there was. 0 in files from before either.
    pub rules: u32,
    pub styles: u32,
    /// [`crate::corrections::Corrections::mark`]
    pub corrections: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Today {
    /// The local day these mixes are for (see [`crate::job::local_day`]).
    pub day: u32,
    /// When they were built, Unix seconds.
    pub built_at: u32,
    /// Library Mixes: there was too little history to go on.
    pub cold: bool,
    /// The day of the last full clustering.
    pub clustered_on: u32,
    /// Songs whose sound was known then.
    pub sounds: u32,
    pub inputs: Inputs,
    /// Ordered by slot.
    pub clusters: Vec<Cluster>,
    /// The albums the last clustering put in no cluster, as one track from
    /// each: music that is like nothing else in the library.
    pub left_out: Vec<TrackId>,
    /// Ordered by slot. A slot whose mix came out empty is left out.
    pub mixes: Vec<SavedMix>,
    /// Earlier days' mixes, newest first.
    pub recent: Vec<Past>,
}

fn pool_letter(pool: Pool) -> char {
    match pool {
        Pool::Familiar => 'F',
        Pool::Rediscover => 'R',
        Pool::Unheard => 'U',
        Pool::Filler => 'X',
    }
}

fn pool_from(letter: &str) -> Option<Pool> {
    Some(match letter {
        "F" => Pool::Familiar,
        "R" => Pool::Rediscover,
        "U" => Pool::Unheard,
        "X" => Pool::Filler,
        _ => return None,
    })
}

/// Tabs and line breaks would break the format; nothing else is touched.
fn one_field(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c == '\t' || c == '\n' || c == '\r' {
                ' '
            } else {
                c
            }
        })
        .collect()
}

fn ids(list: &[TrackId]) -> String {
    list.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_ids(text: &str) -> Result<Vec<TrackId>, String> {
    text.split_whitespace()
        .map(|id| id.parse().map_err(|_| format!("not a track id: {id}")))
        .collect()
}

impl Today {
    pub fn mix(&self, slot: u8) -> Option<&SavedMix> {
        self.mixes.iter().find(|m| m.slot == slot)
    }

    pub fn to_text(&self) -> String {
        use std::fmt::Write;
        let mut out = String::new();
        let _ = writeln!(out, "{HEADER}");
        let _ = writeln!(out, "day\t{}", self.day);
        let _ = writeln!(out, "built\t{}", self.built_at);
        let _ = writeln!(out, "cold\t{}", u8::from(self.cold));
        let _ = writeln!(out, "clustered_on\t{}", self.clustered_on);
        if self.sounds > 0 {
            let _ = writeln!(out, "sounds\t{}", self.sounds);
        }
        let i = &self.inputs;
        let _ = writeln!(
            out,
            "inputs\t{}\t{}\t{}",
            i.library_next_id, i.library_tracks, i.events
        );
        // Only if it was chosen: a file without it is as it always was.
        if i.adventurousness != Adventurousness::default() {
            let _ = writeln!(out, "adventurousness\t{}", i.adventurousness.word());
        }
        if (i.rules, i.styles, i.corrections) != (0, 0, 0) {
            let _ = writeln!(out, "rules\t{}\t{}\t{}", i.rules, i.styles, i.corrections);
        }
        for c in &self.clusters {
            let _ = writeln!(out, "cluster\t{}\t{}", c.slot, ids(&c.anchors));
        }
        if !self.left_out.is_empty() {
            let _ = writeln!(out, "left_out\t{}", ids(&self.left_out));
        }
        for m in &self.mixes {
            let _ = writeln!(
                out,
                "mix\t{}\t{}\t{}",
                m.slot,
                one_field(&m.title),
                one_field(&m.subtitle)
            );
            for p in &m.picks {
                let why = match p.why {
                    Why::Familiar => "familiar".to_string(),
                    Why::Rediscover { last_played } => format!("rediscover\t{last_played}"),
                    Why::KnownArtist => "artist".to_string(),
                    Why::SimilarTo { seed } => format!("similar\t{seed}"),
                    Why::New => "new".to_string(),
                    Why::Fits => "fits".to_string(),
                    Why::Added { added } => format!("added\t{added}"),
                };
                let _ = writeln!(
                    out,
                    "pick\t{}\t{}\t{}\t{why}",
                    m.slot,
                    p.track,
                    pool_letter(p.pool)
                );
            }
        }
        for r in &self.recent {
            let _ = writeln!(out, "recent\t{}\t{}\t{}", r.day, r.slot, ids(&r.tracks));
        }
        out
    }

    pub fn parse(text: &str) -> Result<Today, String> {
        let mut lines = text.lines();
        if lines.next().map(str::trim_end) != Some(HEADER) {
            return Err(format!("not a DACOS mixes file (expected \"{HEADER}\")"));
        }
        let mut today = Today::default();
        for (n, line) in lines.enumerate() {
            if line.is_empty() {
                continue;
            }
            let f: Vec<&str> = line.split('\t').collect();
            let fail = |what: &str| format!("line {}: {what}", n + 2);
            let num = |i: usize| -> Result<u64, String> {
                f.get(i)
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| fail("a number is missing or malformed"))
            };
            match f[0] {
                "day" => today.day = num(1)? as u32,
                "built" => today.built_at = num(1)? as u32,
                "cold" => today.cold = num(1)? != 0,
                "clustered_on" => today.clustered_on = num(1)? as u32,
                "sounds" => today.sounds = num(1)? as u32,
                "inputs" => {
                    today.inputs = Inputs {
                        library_next_id: num(1)? as u32,
                        library_tracks: num(2)? as u32,
                        events: num(3)?,
                        ..today.inputs
                    }
                }
                "adventurousness" => {
                    let word = f.get(1).copied().unwrap_or("");
                    today.inputs.adventurousness =
                        Adventurousness::from_word(word).unwrap_or_default();
                }
                "rules" => {
                    today.inputs.rules = num(1)? as u32;
                    today.inputs.styles = num(2)? as u32;
                    today.inputs.corrections = num(3).unwrap_or(0) as u32;
                }
                "cluster" => today.clusters.push(Cluster {
                    slot: num(1)? as u8,
                    anchors: parse_ids(f.get(2).copied().unwrap_or("")).map_err(|e| fail(&e))?,
                }),
                "left_out" => {
                    today.left_out =
                        parse_ids(f.get(1).copied().unwrap_or("")).map_err(|e| fail(&e))?
                }
                "mix" => today.mixes.push(SavedMix {
                    slot: num(1)? as u8,
                    title: f.get(2).copied().unwrap_or("").to_string(),
                    subtitle: f.get(3).copied().unwrap_or("").to_string(),
                    picks: Vec::new(),
                }),
                "pick" => {
                    let slot = num(1)? as u8;
                    let pool = f
                        .get(3)
                        .and_then(|l| pool_from(l))
                        .ok_or_else(|| fail("unknown pool"))?;
                    let why = match f.get(4).copied() {
                        Some("familiar") => Why::Familiar,
                        Some("rediscover") => Why::Rediscover {
                            last_played: num(5)? as u32,
                        },
                        Some("artist") => Why::KnownArtist,
                        Some("similar") => Why::SimilarTo {
                            seed: num(5)? as u32,
                        },
                        Some("new") => Why::New,
                        Some("added") => Why::Added {
                            added: num(5)? as u32,
                        },
                        // A reason from a newer version still plays.
                        _ => Why::Fits,
                    };
                    let mix = today
                        .mixes
                        .iter_mut()
                        .find(|m| m.slot == slot)
                        .ok_or_else(|| fail("a pick for a mix that was not declared"))?;
                    mix.picks.push(SavedPick {
                        track: num(2)? as u32,
                        pool,
                        why,
                    });
                }
                "recent" => today.recent.push(Past {
                    day: num(1)? as u32,
                    slot: num(2)? as u8,
                    tracks: parse_ids(f.get(3).copied().unwrap_or("")).map_err(|e| fail(&e))?,
                }),
                _ => {}
            }
        }
        Ok(today)
    }

    pub fn read(path: &Path) -> Result<Today, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Today::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Writes to a temporary file and renames it, so a crash or a pulled card
    /// leaves either the old file or the new one.
    pub fn write(&self, path: &Path) -> Result<(), String> {
        let mut temporary = path.as_os_str().to_owned();
        temporary.push(".tmp");
        let temporary = Path::new(&temporary);
        std::fs::write(temporary, self.to_text())
            .map_err(|e| format!("{}: {e}", temporary.display()))?;
        std::fs::rename(temporary, path).map_err(|e| format!("{}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Today {
        Today {
            day: 20_805,
            built_at: 1_797_600_000,
            cold: false,
            clustered_on: 20_800,
            sounds: 940,
            inputs: Inputs {
                library_next_id: 1_300,
                library_tracks: 1_250,
                events: 2_711,
                adventurousness: Adventurousness::Familiar,
                rules: 2,
                styles: 7,
                corrections: 11,
            },
            clusters: vec![
                Cluster {
                    slot: 0,
                    anchors: vec![1, 40, 77],
                },
                Cluster {
                    slot: 2,
                    anchors: vec![300],
                },
            ],
            left_out: vec![12, 500],
            mixes: vec![
                SavedMix {
                    slot: 0,
                    title: "Hard Bop · Modal Jazz".into(),
                    subtitle: "Odile Hartmann Trio, Renzo Albiani and more".into(),
                    picks: vec![
                        SavedPick {
                            track: 41,
                            pool: Pool::Familiar,
                            why: Why::Familiar,
                        },
                        SavedPick {
                            track: 3,
                            pool: Pool::Rediscover,
                            why: Why::Rediscover {
                                last_played: 1_780_000_000,
                            },
                        },
                        SavedPick {
                            track: 78,
                            pool: Pool::Unheard,
                            why: Why::KnownArtist,
                        },
                        SavedPick {
                            track: 79,
                            pool: Pool::Unheard,
                            why: Why::SimilarTo { seed: 41 },
                        },
                        SavedPick {
                            track: 81,
                            pool: Pool::Unheard,
                            why: Why::New,
                        },
                        SavedPick {
                            track: 80,
                            pool: Pool::Filler,
                            why: Why::Fits,
                        },
                    ],
                },
                SavedMix {
                    slot: 2,
                    title: "Daily Mix 3".into(),
                    subtitle: String::new(),
                    picks: Vec::new(),
                },
            ],
            recent: vec![
                Past {
                    day: 20_804,
                    slot: 0,
                    tracks: vec![41, 42, 43],
                },
                Past {
                    day: 20_803,
                    slot: 2,
                    tracks: Vec::new(),
                },
            ],
        }
    }

    #[test]
    fn text_round_trips() {
        let today = sample();
        let text = today.to_text();
        assert!(text.starts_with("#dacos-today v1\n"));
        assert_eq!(Today::parse(&text).unwrap(), today);
    }

    #[test]
    fn a_tab_in_a_title_cannot_break_the_file() {
        let mut today = sample();
        today.mixes[0].title = "Hard\tBop\nModal".into();
        let back = Today::parse(&today.to_text()).unwrap();
        assert_eq!(back.mixes[0].title, "Hard Bop Modal");
        assert_eq!(back.mixes[0].picks, today.mixes[0].picks);
    }

    #[test]
    fn unknown_lines_and_reasons_are_tolerated() {
        let text = "#dacos-today v1\nday\t5\nfuture\tthing\nmix\t1\tA\tB\n\
                    pick\t1\t9\tU\tmoonphase\t3\n";
        let today = Today::parse(text).unwrap();
        assert_eq!(today.day, 5);
        assert_eq!(
            today.mixes[0].picks,
            [SavedPick {
                track: 9,
                pool: Pool::Unheard,
                why: Why::Fits
            }]
        );
    }

    #[test]
    fn other_files_and_broken_lines_are_refused() {
        assert!(Today::parse("#dacos-library next_id=3\n").is_err());
        assert!(Today::parse("").is_err());
        let orphan = "#dacos-today v1\npick\t4\t9\tF\tfamiliar\n";
        assert!(Today::parse(orphan).unwrap_err().contains("line 2"));
        let bad = "#dacos-today v1\nday\tsoon\n";
        assert!(Today::parse(bad).unwrap_err().contains("line 2"));
    }

    #[test]
    fn writing_replaces_the_file_whole() {
        let dir = std::env::temp_dir().join(format!("dacos-today-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("today.tsv");
        let mut today = sample();
        today.write(&path).unwrap();
        today.day += 1;
        today.write(&path).unwrap();
        assert_eq!(Today::read(&path).unwrap(), today);
        assert!(!dir.join("today.tsv.tmp").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
