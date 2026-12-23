//! Finding artists, albums and songs by the beginnings of their words.
//!
//! What is typed on the player is short and has no accents, so names are
//! compared folded: "bjork" finds Björk, "acdc" finds AC/DC, and a Hebrew
//! letter finds its final form.
//!
//! A finger is wider than a key, so two more things are known here. From what
//! has been typed and the names there are, which letter is likely to come
//! next ([`Search::next`]): the keyboard makes the areas of those larger. And
//! from where each touch fell, which names were nearly typed
//! ([`Search::nearly`]).

use std::collections::HashMap;

use dacos_library::normalize::strict;

use crate::catalog::{AlbumId, ArtistId, Catalog, TrackId};

/// Something in the library that was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    Artist(ArtistId),
    Album(AlbumId),
    Song(TrackId),
}

/// The letters a touch was near, and how far it was from each: nothing for
/// the nearest, and about 4.5 for the key beside it when a key was hit in its
/// middle. Empty for a key that was pressed with the buttons.
pub type Near = Vec<(char, f32)>;

/// How likely each letter is to be typed next. Only how they compare counts.
#[derive(Debug, Clone, Default)]
pub struct Odds(HashMap<char, f32>);

impl Odds {
    pub fn of(&self, letter: char) -> f32 {
        self.0.get(&letter).copied().unwrap_or(0.0)
    }
}

/// What the names that go on from what was typed count for; the rest is which
/// letters follow each other in all of them, for what is not in the library.
const NAMES_COUNT: f32 = 0.85;
/// Fewer letters than this are nearly anything.
const NEARLY_FROM: usize = 3;
/// How far the touches may have been from a name, for each letter.
const NEARLY: f32 = 0.9;

/// How well a name answers what was typed; the least is the best.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    /// It is the whole name.
    Whole,
    /// The name begins with it.
    Start,
    /// Every word typed begins a word of the name.
    Words,
    /// The same, with the artist's name helping: "sia chand".
    WithArtist,
}

struct Entry {
    /// The folded name, and after it the artist's.
    text: String,
    name_len: usize,
    what: Found,
}

/// The names of a library, ready to be looked through.
pub struct Search {
    /// Artists, albums, songs, each in the library's order.
    entries: Vec<Entry>,
    /// How often a letter comes after another, or a space, in the names.
    pairs: HashMap<(char, char), f32>,
}

/// A name with everything that is not typed taken out.
fn fold(text: &str) -> String {
    let plain: String = text
        .chars()
        // Hebrew points, and the marks in abbreviations.
        .filter(|c| !matches!(c, '\u{591}'..='\u{5c7}' | '\u{5f3}' | '\u{5f4}'))
        .map(|c| match c {
            'ך' => 'כ',
            'ם' => 'מ',
            'ן' => 'נ',
            'ף' => 'פ',
            'ץ' => 'צ',
            c => c,
        })
        .collect();
    strict(&plain)
}

/// A letter as names have it here, if that is one letter.
fn fold_letter(letter: char) -> Option<char> {
    let folded = fold(letter.encode_utf8(&mut [0; 4]));
    let mut letters = folded.chars();
    letters.next().filter(|_| letters.next().is_none())
}

/// The key a folded letter is typed with: at the end of a word, its final
/// form.
fn key_of(letter: char, ends: bool) -> char {
    match letter {
        'כ' if ends => 'ך',
        'מ' if ends => 'ם',
        'נ' if ends => 'ן',
        'פ' if ends => 'ף',
        'צ' if ends => 'ץ',
        letter => letter,
    }
}

/// The places in a text where a word begins.
fn words(text: &str) -> impl Iterator<Item = usize> {
    let after = text.match_indices(' ').map(|(at, _)| at + 1);
    std::iter::once(0).chain(after)
}

/// The key that comes first in a text, unless its word is over.
fn first_key(text: &str) -> Option<char> {
    let mut letters = text.chars();
    let letter = letters.next().filter(|c| *c != ' ')?;
    Some(key_of(letter, letters.next().is_none_or(|c| c == ' ')))
}

/// `word` begins a word of `text`.
fn begins_a_word(text: &str, word: &str) -> bool {
    text.match_indices(word)
        .any(|(at, _)| at == 0 || text.as_bytes()[at - 1] == b' ')
}

impl Entry {
    fn fit(&self, typed: &str, together: &str) -> Option<Fit> {
        let name = &self.text[..self.name_len];
        let all = |text: &str| typed.split(' ').all(|word| begins_a_word(text, word));
        // "acdc" for AC/DC, and "linkinpark".
        let squeezed = || {
            let mut name = name.chars().filter(|c| *c != ' ');
            together.chars().all(|c| name.next() == Some(c))
        };
        if name == typed {
            Some(Fit::Whole)
        } else if name.starts_with(typed) {
            Some(Fit::Start)
        } else if all(name) || squeezed() {
            Some(Fit::Words)
        } else {
            all(&self.text).then_some(Fit::WithArtist)
        }
    }

    /// How far the touches were from the nearest beginning of a word in the
    /// name, and whether that is the name's own.
    fn off(&self, touches: &[Near], most: f32) -> Option<(f32, bool)> {
        let from = |at: usize| Some((off(&self.text[at..], touches, most)?, at > 0));
        words(&self.text[..self.name_len])
            .filter_map(from)
            .min_by(|(a, _), (b, _)| a.total_cmp(b))
    }
}

/// How far the touches were from the beginning of a text, if that is not
/// further than `most`. A space that was left out is none the worse.
fn off(text: &str, touches: &[Near], most: f32) -> Option<f32> {
    let mut letters = text.chars().peekable();
    let mut sum = 0.0;
    for touch in touches {
        let typed = |c: char| touch.iter().find(|(near, _)| *near == c);
        if letters.peek() == Some(&' ') && typed(' ').is_none() {
            letters.next();
        }
        sum += typed(letters.next()?)?.1;
        if sum > most {
            return None;
        }
    }
    Some(sum)
}

impl Search {
    pub fn new(catalog: &Catalog) -> Search {
        let entry = |name: &str, artist: &str, what| {
            let mut text = fold(name);
            let name_len = text.len();
            if !artist.is_empty() {
                text.push(' ');
                text += &fold(artist);
            }
            Entry {
                text,
                name_len,
                what,
            }
        };
        let by = |artist| catalog.artist_name(artist);
        let artists = catalog.artists().iter();
        let artists = artists.map(|a| entry(&a.name, "", Found::Artist(a.id)));
        let albums = catalog.albums().iter();
        let albums = albums.map(|a| entry(&a.title, by(a.artist), Found::Album(a.id)));
        let songs = catalog.tracks().iter();
        let songs = songs.map(|t| entry(&t.title, by(t.artist), Found::Song(t.id)));
        let entries: Vec<Entry> = artists.chain(albums).chain(songs).collect();
        let mut pairs = HashMap::new();
        for entry in &entries {
            let name = &entry.text[..entry.name_len];
            let mut before = ' ';
            for (at, letter) in name.char_indices() {
                if let Some(key) = first_key(&name[at..]) {
                    *pairs.entry((before, key)).or_default() += 1.0;
                }
                before = letter;
            }
        }
        Search { entries, pairs }
    }

    /// How likely each letter is to come next: the ones the names go on with
    /// that have all that was typed, and a little of what follows the last
    /// letter anywhere.
    pub fn next(&self, typed: &str) -> Odds {
        let folded = fold(typed);
        let over = typed.ends_with(' ') || folded.is_empty();
        let (before, word) = match folded.rsplit_once(' ') {
            _ if over => (folded.as_str(), ""),
            Some((before, word)) => (before, word),
            None => ("", folded.as_str()),
        };
        let mut names: HashMap<char, f32> = HashMap::new();
        for entry in &self.entries {
            // After a word the artist's name may come, as when searching.
            let text = match before {
                "" => &entry.text[..entry.name_len],
                _ => &entry.text,
            };
            if !before.is_empty() && !before.split(' ').all(|w| begins_a_word(text, w)) {
                continue;
            }
            let rests = words(text).filter_map(|at| text[at..].strip_prefix(word));
            for key in rests.filter_map(first_key) {
                *names.entry(key).or_default() += 1.0;
            }
        }
        let last = word.chars().next_back().unwrap_or(' ');
        let anywhere = |key| self.pairs.get(&(last, key)).copied().unwrap_or(0.0) + 0.5;
        let mut keys: Vec<char> = self.pairs.keys().map(|&(_, key)| key).collect();
        keys.sort_unstable();
        keys.dedup();
        let in_names: f32 = names.values().sum();
        let in_all: f32 = keys.iter().map(|&key| anywhere(key)).sum();
        let odds = keys.into_iter().map(|key| {
            let all = anywhere(key) / in_all;
            let odds = if in_names > 0.0 {
                let here = names.get(&key).copied().unwrap_or(0.0) / in_names;
                NAMES_COUNT * here + (1.0 - NAMES_COUNT) * all
            } else {
                all
            };
            (key, odds)
        });
        Odds(odds.collect())
    }

    /// The names that were nearly typed and do not fit as it is, the nearest
    /// first. `touches` has what each letter of `typed` was near.
    pub fn nearly(&self, typed: &str, touches: &[Near], n: usize) -> Vec<Found> {
        let mut near: Vec<Near> = Vec::new();
        for (letter, touch) in typed.chars().zip(touches) {
            if letter == ' ' {
                if near.last().is_some_and(|last| last[0].0 != ' ') {
                    near.push(vec![(' ', 0.0)]);
                }
            } else if let Some(typed) = fold_letter(letter) {
                let mut letters: Near = touch
                    .iter()
                    .filter_map(|&(c, off)| Some((fold_letter(c)?, off)))
                    .collect();
                if letters.iter().all(|(c, _)| *c != typed) {
                    letters.push((typed, 0.0));
                }
                // The nearer of a letter and its final form.
                letters.sort_by(|(_, a), (_, b)| a.total_cmp(b));
                near.push(letters);
            }
        }
        near.pop_if(|last| last[0].0 == ' ');
        if near.len() < NEARLY_FROM {
            return Vec::new();
        }
        let most = NEARLY * near.len() as f32;
        let folded = fold(typed);
        let together = folded.replace(' ', "");
        let mut found: Vec<(f32, bool, Found)> = self
            .entries
            .iter()
            .filter_map(|e| Some((e, e.off(&near, most)?)))
            .filter(|(e, _)| e.fit(&folded, &together).is_none())
            .map(|(e, (off, inside))| (off, inside, e.what))
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        found.into_iter().take(n).map(|(.., what)| what).collect()
    }

    /// Everything that fits what was typed: artists, then albums, then songs,
    /// the best of each first.
    pub fn find(&self, typed: &str) -> Vec<Found> {
        let mut found = self.fits(typed);
        found.sort_by_key(|&(fit, what)| (kind(what), fit));
        found.into_iter().map(|(_, what)| what).collect()
    }

    /// The best `n` of all, and whether there is anything at all.
    pub fn best(&self, typed: &str, n: usize) -> Vec<Found> {
        let mut found = self.fits(typed);
        found.sort_by_key(|&(fit, what)| (fit, kind(what)));
        found.into_iter().take(n).map(|(_, what)| what).collect()
    }

    fn fits(&self, typed: &str) -> Vec<(Fit, Found)> {
        let typed = fold(typed);
        if typed.is_empty() {
            return Vec::new();
        }
        let together = typed.replace(' ', "");
        let fits = |e: &Entry| Some((e.fit(&typed, &together)?, e.what));
        self.entries.iter().filter_map(fits).collect()
    }
}

fn kind(what: Found) -> u8 {
    match what {
        Found::Artist(_) => 0,
        Found::Album(_) => 1,
        Found::Song(_) => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{Album, Artist, Track};

    /// Artists with one album each, and its songs.
    fn library(of: &[(&str, &str, &[&str])]) -> Catalog {
        let (mut artists, mut albums, mut tracks) = (Vec::new(), Vec::new(), Vec::new());
        for (id, (artist, album, songs)) in (1..).zip(of) {
            artists.push(Artist {
                id,
                name: artist.to_string(),
            });
            albums.push(Album {
                id,
                artist: id,
                title: album.to_string(),
                year: 2000,
                tint: [0, 0, 0],
            });
            for (n, title) in (1..).zip(songs.iter()) {
                tracks.push(Track {
                    id: id * 100 + n,
                    album: id,
                    artist: id,
                    title: title.to_string(),
                    duration_s: 200,
                    number: n,
                });
            }
        }
        Catalog::new(artists, albums, tracks, Vec::new())
    }

    fn songs() -> Catalog {
        library(&[
            ("Björk", "Début", &["Human Behaviour", "Venus as a Boy"]),
            ("AC/DC", "Back in Black", &["Hells Bells", "Back in Black"]),
            (
                "Sia",
                "1000 Forms of Fear",
                &["Chandelier", "Big Girls Cry"],
            ),
            ("שלום חנוך", "חתונה לבנה", &["מחכים למשיח", "אדם בתוך עצמו"]),
            ("The Asian Sirens", "Siamese", &["Black Siam"]),
        ])
    }

    #[test]
    fn names_are_found_as_they_are_typed() {
        let search = Search::new(&songs());
        use Found::{Album, Artist, Song};
        // Without accents, capitals or signs.
        assert_eq!(search.best("bjork", 1), [Artist(1)]);
        assert_eq!(search.best("debu", 1), [Album(1)]);
        assert_eq!(search.best("acdc", 1), [Artist(2)]);
        assert_eq!(search.best("AC DC", 1), [Artist(2)]);
        // By the beginning of any word, but not by its middle.
        assert_eq!(search.find("venus boy"), [Song(102)]);
        assert_eq!(search.best("boy", 1), [Song(102)]);
        assert!(search.find("ehaviour").is_empty());
        // A song with its artist's name, either way round.
        assert_eq!(search.find("sia chand"), [Song(301)]);
        assert_eq!(search.find("chand sia"), [Song(301)]);
        for nothing in ["", " ", "...", "zzz"] {
            assert!(search.find(nothing).is_empty(), "{nothing:?}");
        }
    }

    #[test]
    fn hebrew_is_found_whichever_form_a_letter_has() {
        let search = Search::new(&songs());
        assert_eq!(search.best("שלום", 1), [Found::Artist(4)]);
        assert_eq!(search.best("שלומ", 1), [Found::Artist(4)]);
        assert_eq!(search.best("אדמ", 1), [Found::Song(402)]);
        assert_eq!(search.best("משיח", 1), [], "in the middle of a word");
        assert_eq!(fold("צה״ל שָׁלוֹם"), "צהל שלומ");
    }

    #[test]
    fn the_whole_name_comes_before_one_that_begins_with_it() {
        let search = Search::new(&songs());
        use Found::{Album, Artist, Song};
        assert_eq!(search.best("sia", 2), [Artist(3), Album(5)]);
        // The list has artists, albums and songs, whatever fits best.
        assert_eq!(
            search.find("sia"),
            [
                Artist(3),
                Album(5),
                Album(3),
                Song(501),
                Song(301),
                Song(302)
            ]
        );
        assert_eq!(search.best("back in black", 3), [Album(2), Song(202)]);
    }

    /// Letters hit in their middles, but for those given with what else they
    /// were near.
    fn touches(typed: &str, near: &[(usize, char, f32)]) -> Vec<Near> {
        let mut touches: Vec<Near> = typed.chars().map(|c| vec![(c, 0.0)]).collect();
        for &(at, letter, off) in near {
            touches[at].push((letter, off));
        }
        touches
    }

    #[test]
    fn the_letters_that_names_go_on_with_are_likely() {
        let search = Search::new(&songs());
        let likeliest = |typed: &str| {
            let odds = search.next(typed);
            let letters = ('a'..='z').chain('א'..='ת');
            letters.max_by(|a, b| odds.of(*a).total_cmp(&odds.of(*b)))
        };
        assert_eq!(likeliest("bj"), Some('o'));
        assert_eq!(likeliest("back in blac"), Some('k'));
        // In any order, and with the artist's name after a song's.
        assert_eq!(likeliest("boy ven"), Some('u'));
        assert_eq!(likeliest("chandelier si"), Some('a'));
        // A final letter where its word ends, and not before.
        assert_eq!(likeliest("שלו"), Some('ם'));
        assert_eq!(likeliest("אד"), Some('ם'));
        assert_eq!(likeliest("חת"), Some('ו'));
        // What is in no name goes by the letters that follow each other.
        let odds = search.next("qqb");
        assert!(odds.of('l') > odds.of('z'));
        // And no letter is out of the question.
        let odds = search.next("bj");
        assert!("bjorkdebut".chars().all(|c| odds.of(c) > 0.0));
    }

    #[test]
    fn a_name_that_was_nearly_typed_is_found() {
        let search = Search::new(&songs());
        use Found::{Album, Artist, Song};
        // "bkork": between J and K.
        let slip = touches("bkork", &[(1, 'j', 0.6)]);
        assert!(search.find("bkork").is_empty());
        assert_eq!(search.nearly("bkork", &slip, 5), [Artist(1)]);
        // Nothing else was near.
        let far = touches("bkork", &[]);
        assert!(search.nearly("bkork", &far, 5).is_empty());
        // Any word of a name can begin it, spaces can be left out, and the
        // name that begins with it comes first.
        let slip = touches("blsck", &[(2, 'a', 0.5)]);
        assert_eq!(search.nearly("blsck", &slip, 1), [Song(501)]);
        assert!(search.nearly("blsck", &slip, 5).contains(&Album(2)));
        let slip = touches("gurlscry", &[(1, 'i', 0.5)]);
        assert_eq!(search.nearly("gurlscry", &slip, 5), [Song(302)]);
        // What fits as it is does not come twice, and two letters are nearly
        // anything.
        assert!(search.nearly("sia", &touches("sia", &[]), 5).is_empty());
        let short = touches("bk", &[(1, 'j', 0.1)]);
        assert!(search.nearly("bk", &short, 5).is_empty());
        // Hebrew, with either form of a letter.
        let slip = touches("שלון", &[(3, 'ם', 0.4)]);
        assert_eq!(search.nearly("שלון", &slip, 5), [Artist(4)]);
        // Keys pressed with the buttons were near nothing else.
        assert!(search.nearly("bkork", &vec![Near::new(); 5], 5).is_empty());
    }

    /// `cargo test --release -p dacos-ui-model -- --ignored --nocapture cost_of`
    #[test]
    #[ignore = "a timing run"]
    fn cost_of_searching_a_large_library() {
        let titles: Vec<String> = (0..10).map(|n| format!("Some Title Number {n}")).collect();
        let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
        let of = vec![("The Name of an Artist", "An Album's Name", &titles[..]); 2_000];
        let catalog = library(&of);
        let started = std::time::Instant::now();
        let search = Search::new(&catalog);
        println!("20,000 songs made ready in {:?}", started.elapsed());
        for typed in ["s", "some ti", "zz"] {
            let started = std::time::Instant::now();
            let n = search.find(typed).len();
            println!("{typed:?}: {n} found in {:?}", started.elapsed());
            let started = std::time::Instant::now();
            search.next(typed);
            println!("  and the letters after it in {:?}", started.elapsed());
        }
        for typed in ["some tit", "sone tirle nu"] {
            let near = |c| ('a'..='z').map(move |n| (n, if n == c { 0.0 } else { 0.8 }));
            let touches: Vec<Near> = typed.chars().map(|c| near(c).collect()).collect();
            let started = std::time::Instant::now();
            let n = search.nearly(typed, &touches, 10).len();
            println!("{typed:?}: {n} nearly in {:?}", started.elapsed());
        }
    }
}
