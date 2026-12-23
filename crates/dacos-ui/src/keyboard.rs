//! Where the keys of the keyboard lie, and which of them a finger is on.

use dacos_ui_model::search::Near;
use dacos_ui_model::{Key, Layer};

/// The panel's width, across which ten keys of a row lie.
const WIDTH: f32 = 240.0;
const KEY: f32 = WIDTH / 10.0;
const ROWS: usize = 4;

/// How far a finger strays from the middle of a key, sideways and up or down:
/// what a place counts for against what is likely to be typed.
const STRAY: (f32, f32) = (8.0, 10.0);
/// The most a letter can be favoured over another. The line between two keys
/// beside each other then moves by at most 7 of the 12 pixels to the middle
/// of one, so that the middle of a key always types it.
const FAVOUR: f32 = 2.6;
/// Letters further from a touch than this were not meant: a little more than
/// the key beside one that was hit in its middle.
const NEAR: f32 = 4.6;

/// A key and its place: the row, its left edge and its width. They leave no
/// gaps, so that a finger is always on one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Place {
    pub key: Key,
    pub row: usize,
    pub x: f32,
    pub width: f32,
}

pub(crate) fn places(layer: Layer) -> Vec<Place> {
    let mut places = Vec::new();
    for (row, keys) in layer.rows().into_iter().enumerate() {
        if layer == Layer::Numbers {
            let width = WIDTH / keys.len() as f32;
            for (at, key) in keys.into_iter().enumerate() {
                let x = at as f32 * width;
                places.push(Place { key, row, x, width });
            }
            continue;
        }
        // Characters are all of one width, but for the few on the third row
        // of figures, and what is left goes to the keys at the ends.
        let chars = keys.iter().filter(|k| matches!(k, Key::Char(_))).count();
        let char_width = if row == 2 && chars < 7 {
            KEY * 7.0 / chars as f32
        } else {
            KEY
        };
        let others = keys.len() - chars;
        let left = WIDTH - chars as f32 * char_width;
        let mut x = if others == 0 { left / 2.0 } else { 0.0 };
        for key in keys {
            let width = match key {
                Key::Char(_) => char_width,
                Key::Space => WIDTH - (others - 1) as f32 * 58.0,
                _ if row == 3 => 58.0,
                _ => left / others as f32,
            };
            places.push(Place { key, row, x, width });
            x += width;
        }
    }
    places
}

/// The key at a place, `y` counted from the top of the first row: the
/// nearest one in the row there.
pub(crate) fn at(layer: Layer, x: f32, y: f32, step: f32) -> usize {
    let row = ((y / step).max(0.0) as usize).min(ROWS - 1);
    let away = |p: &Place| (p.x - x).max(x - p.x - p.width).max(0.0);
    places(layer)
        .iter()
        .enumerate()
        .filter(|(_, p)| p.row == row)
        .min_by(|(_, a), (_, b)| away(a).total_cmp(&away(b)))
        .map_or(0, |(i, _)| i)
}

/// How far a place is from the middle of a key.
fn away(place: &Place, x: f32, y: f32, step: f32) -> f32 {
    let dx = (x - place.x - place.width / 2.0) / STRAY.0;
    let dy = (y - (place.row as f32 + 0.5) * step) / STRAY.1;
    (dx * dx + dy * dy) / 2.0
}

/// The key at a place while words are typed: a letter that is likely to come
/// next has a larger area, and the others make room. `odds` is how likely
/// each is. Keys that are not letters stay as they are.
pub(crate) fn likely_at(
    layer: Layer,
    (x, y): (f32, f32),
    step: f32,
    odds: impl Fn(char) -> f32,
) -> usize {
    let fixed = at(layer, x, y, step);
    let places = places(layer);
    if !matches!(places[fixed].key, Key::Char(_)) {
        return fixed;
    }
    let letters = places.iter().enumerate().filter_map(|(i, p)| match p.key {
        Key::Char(c) => Some((i, p, odds(c))),
        _ => None,
    });
    let letters: Vec<_> = letters.collect();
    let top = letters.iter().map(|l| l.2).fold(0.0, f32::max);
    let cost = |&(_, place, odds): &(usize, &Place, f32)| {
        let favour = if top > 0.0 { (odds / top).ln() } else { 0.0 };
        away(place, x, y, step) - favour.max(-FAVOUR)
    };
    letters
        .iter()
        .min_by(|a, b| cost(a).total_cmp(&cost(b)))
        .map_or(fixed, |l| l.0)
}

/// The letters a touch was near, and how much further each was than the
/// nearest.
pub(crate) fn near(layer: Layer, (x, y): (f32, f32), step: f32) -> Near {
    let letter = |p: &Place| match p.key {
        Key::Char(c) => Some((c, away(p, x, y, step))),
        _ => None,
    };
    let mut near: Near = places(layer).iter().filter_map(letter).collect();
    let least = near.iter().map(|n| n.1).fold(f32::MAX, f32::min);
    near.iter_mut().for_each(|n| n.1 -= least);
    near.retain(|n| n.1 <= NEAR);
    near
}

#[cfg(test)]
mod tests {
    use dacos_ui_model::Catalog;
    use dacos_ui_model::catalog::{Track, demo};
    use dacos_ui_model::search::{Found, Search};

    use super::*;

    #[test]
    fn the_keys_fill_the_panel_and_each_is_found_under_a_finger() {
        for layer in [
            Layer::Lower,
            Layer::Upper,
            Layer::Figures,
            Layer::Signs,
            Layer::Find,
            Layer::Hebrew,
        ] {
            let places = places(layer);
            assert_eq!(
                places.iter().map(|p| p.key).collect::<Vec<_>>(),
                layer.keys()
            );
            for (i, place) in places.iter().enumerate() {
                assert!(place.width >= 24.0 && place.x >= 0.0);
                assert!(place.x + place.width <= WIDTH + 0.01, "{place:?}");
                let (x, y) = (place.x + place.width / 2.0, place.row as f32 * 45.0 + 20.0);
                assert_eq!(at(layer, x, y, 45.0), i);
            }
            // Beside the ends of a short row, and below the last one.
            assert_eq!(places[at(layer, 0.0, 60.0, 45.0)].row, 1);
            assert_eq!(places[at(layer, 239.0, 500.0, 45.0)].key, Key::Join);
        }
    }

    const STEP: f32 = 45.0;

    /// The middle of a letter's key.
    fn middle(layer: Layer, letter: char) -> Option<(f32, f32)> {
        let places = places(layer);
        let place = places.iter().find(|p| p.key == Key::Char(letter))?;
        let y = (place.row as f32 + 0.5) * STEP;
        Some((place.x + place.width / 2.0, y))
    }

    #[test]
    fn a_likely_letter_has_more_room_and_no_key_loses_its_middle() {
        for layer in [Layer::Find, Layer::Hebrew] {
            let places = places(layer);
            let letters = places.iter().filter_map(|p| match p.key {
                Key::Char(c) => Some(c),
                _ => None,
            });
            for likely in letters {
                // As one sided as it can be.
                let odds = |c| if c == likely { 1.0 } else { 0.0 };
                let on = |x, y| places[likely_at(layer, (x, y), STEP, odds)].key;
                for place in &places {
                    let (x, y) = (place.x + place.width / 2.0, place.row as f32 * STEP);
                    for (dx, dy) in [(0.0, 7.0), (0.0, 38.0), (-4.9, 22.5), (4.9, 22.5)] {
                        assert_eq!(on(x + dx, y + dy), place.key, "beside {likely}");
                    }
                    // The other keys keep all of theirs.
                    if !matches!(place.key, Key::Char(_)) {
                        for x in [place.x + 0.1, place.x + place.width - 0.1] {
                            assert_eq!(on(x, y + 1.0), place.key, "beside {likely}");
                        }
                    }
                }
            }
        }
        // After "gl", A reaches into S, which it does not when neither is
        // likely.
        let s = middle(Layer::Find, 's').unwrap();
        let edge = (s.0 - 6.0, s.1);
        let key = |odds: fn(char) -> f32| {
            places(Layer::Find)[likely_at(Layer::Find, edge, STEP, odds)].key
        };
        assert_eq!(key(|_| 0.0), Key::Char('s'));
        assert_eq!(key(|c| if c == 'a' { 0.9 } else { 0.01 }), Key::Char('a'));
    }

    #[test]
    fn a_touch_is_near_the_keys_around_it() {
        let (x, y) = middle(Layer::Find, 'g').unwrap();
        let of = |near: &Near, c| near.iter().find(|n| n.0 == c).map(|n| n.1);
        let hit = near(Layer::Find, (x, y), STEP);
        assert_eq!(of(&hit, 'g'), Some(0.0));
        assert_eq!((of(&hit, 'h'), of(&hit, 'j')), (Some(4.5), None));
        let between = near(Layer::Find, (x + 11.0, y), STEP);
        assert!(of(&between, 'h').unwrap() < 0.5);
    }

    /// What came of typing names with a finger that strays.
    struct Typed {
        letters: usize,
        wrong: usize,
        names: usize,
        found: usize,
        /// Something was asked with "Did you mean".
        asked: usize,
    }

    /// Types the first ten letters of each name, twice, with a finger that
    /// strays by 8 pixels, about 1 mm. A mistake stays, as when nobody looks.
    fn type_all(
        names: &[String],
        search: &Search,
        title: impl Fn(Found) -> String,
        new: bool,
    ) -> Typed {
        let mut seed = 11_u64;
        let mut random = move || {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 40) as f32 + 0.5) / (1_u32 << 24) as f32
        };
        let mut stray = move || {
            let far = (-2.0 * random().ln()).sqrt() * 8.0;
            let (sin, cos) = (random() * std::f32::consts::TAU).sin_cos();
            (far * sin, far * cos)
        };
        let mut all = Typed {
            letters: 0,
            wrong: 0,
            names: 0,
            found: 0,
            asked: 0,
        };
        for name in names.iter().chain(names) {
            let plain: String = name.to_lowercase().chars().take(10).collect();
            let layer = match plain.chars().any(|c| ('א'..='ת').contains(&c)) {
                true => Layer::Hebrew,
                false => Layer::Find,
            };
            if plain
                .trim()
                .chars()
                .any(|c| c != ' ' && middle(layer, c).is_none())
            {
                continue;
            }
            let (mut text, mut touches) = (String::new(), Vec::new());
            for letter in plain.trim().chars() {
                let Some((x, y)) = middle(layer, letter) else {
                    text.push(' ');
                    touches.push(Near::new());
                    continue;
                };
                let (dx, dy) = stray();
                let at_ = ((x + dx).clamp(0.0, 239.0), (y + dy).max(0.0));
                let next = search.next(&text);
                let key = match new {
                    true => likely_at(layer, at_, STEP, |c| next.of(c)),
                    false => at(layer, at_.0, at_.1, STEP),
                };
                let key = places(layer)[key].key;
                all.letters += 1;
                all.wrong += usize::from(key != Key::Char(letter));
                if let Key::Char(c) = key {
                    text.push(c);
                    touches.push(near(layer, at_, STEP));
                }
            }
            let mut found = search.best(&text, 2);
            if new {
                let nearly = search.nearly(&text, &touches, 2 - found.len());
                all.asked += usize::from(!nearly.is_empty());
                found.extend(nearly);
            }
            all.names += 1;
            all.found += usize::from(found.into_iter().any(|f| title(f) == *name));
        }
        all
    }

    fn compare(names: &[String], catalog: &Catalog) -> [Typed; 2] {
        let search = Search::new(catalog);
        let title = |found| match found {
            Found::Artist(id) => catalog.artist_name(id).to_string(),
            Found::Album(id) => catalog.album(id).unwrap().title.clone(),
            Found::Song(id) => catalog.track(id).unwrap().title.clone(),
        };
        let both = [false, true].map(|new| type_all(names, &search, title, new));
        for (typed, how) in both.iter().zip(["fixed keys", "likely keys, nearly found"]) {
            let share = |of: usize, all: usize| 100.0 * of as f32 / all as f32;
            println!(
                "{how}: {:.1} % of {} letters wrong, {:.0} % of {} names in the best two",
                share(typed.wrong, typed.letters),
                typed.letters,
                share(typed.found, typed.names),
                typed.names,
            );
        }
        both
    }

    fn names(catalog: &Catalog) -> Vec<String> {
        let artists = catalog.artists().iter().map(|a| a.name.clone());
        let albums = catalog.albums().iter().map(|a| a.title.clone());
        let songs = catalog.tracks().iter().map(|t| t.title.clone());
        let mut names: Vec<String> = artists.chain(albums).chain(songs).collect();
        names.sort();
        names.dedup();
        names
    }

    #[test]
    fn a_finger_that_strays_types_fewer_wrong_letters_and_finds_more() {
        let catalog = demo();
        let [fixed, likely] = compare(&names(&catalog), &catalog);
        assert!(likely.wrong * 2 < fixed.wrong);
        assert!(likely.found > fixed.found);
    }

    /// `DACOS_NAMES=names.txt cargo test --release -p dacos-ui --lib -- --ignored --nocapture my_names`
    #[test]
    #[ignore = "over the names in a file, one on a line"]
    fn the_same_with_my_names() {
        let path = std::env::var("DACOS_NAMES").expect("a file of names");
        let text = std::fs::read_to_string(path).unwrap();
        let track = |(id, title): (u32, &str)| Track {
            id,
            album: 1,
            artist: 1,
            title: title.into(),
            duration_s: 200,
            number: 1,
        };
        let tracks = (1..).zip(text.lines()).map(track).collect();
        let catalog = Catalog::new(Vec::new(), Vec::new(), tracks, Vec::new());
        compare(&names(&catalog), &catalog);
        // Names that are not there: what is offered then is a guess.
        let other = names(&demo());
        let typed = type_all(&other, &Search::new(&catalog), |_| String::new(), true);
        let (asked, all) = (typed.asked, typed.names);
        println!("of {all} other names, {asked} got a \"Did you mean\"");
    }
}
