//! Searching with a finger: the best two over the keys, all of it in a list,
//! and in Hebrew. One test function, because only one interface can exist at a
//! time.
//!
//! The pictures are in `tests/golden/`. To accept a change:
//! `DACOS_BLESS=1 cargo test -p dacos-ui --test search`

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use dacos_ui::{HEIGHT, TRANSITION_MS, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::catalog::{Album, Artist, Track};
use dacos_ui_model::{App, Catalog, FakePlayer, Page};

fn settle(ui: &mut Ui) {
    ui.advance(TRANSITION_MS as u32 + 50);
    ui.advance(16);
    ui.advance(16);
    assert!(!ui.is_animating());
}

fn touch(ui: &mut Ui, kind: Touch, x: f32, y: f32) -> bool {
    ui.touch(kind, x, y);
    ui.advance(16)
}

fn check(ui: &Ui, name: &str, failures: &mut Vec<String>) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.png"));
    let actual: Vec<u8> = ui
        .frame()
        .iter()
        .flat_map(|&p| rgb565_to_rgb888(p))
        .collect();
    if std::env::var_os("DACOS_BLESS").is_some() {
        let file = BufWriter::new(File::create(&path).unwrap());
        let mut encoder = png::Encoder::new(file, WIDTH as u32, HEIGHT as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&actual).unwrap();
        return;
    }
    let mut reader = png::Decoder::new(BufReader::new(File::open(&path).unwrap()))
        .read_info()
        .unwrap();
    let mut expected = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut expected).unwrap();
    if expected != actual {
        failures.push(name.to_string());
    }
}

const LATIN: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];
const HEBREW: [&str; 3] = ["קראטוןםפ", "שדגכעיחלךף", "זסבהנמצתץ"];

fn tap(ui: &mut Ui, (x, y): (f32, f32)) {
    touch(ui, Touch::Down, x, y);
    touch(ui, Touch::Up, x, y);
    ui.advance(16);
}

/// The middle of a letter's key.
fn key(rows: [&str; 3], c: char) -> (f32, f32) {
    let find = |row: &str| row.chars().position(|k| k == c);
    let (row, at) = (0..3).find_map(|n| Some((n, find(rows[n])?))).unwrap();
    // What is left of a row is shared by the keys beside its letters.
    let left = match (rows == LATIN, row) {
        (true, 1) | (false, 2) => 12.0,
        (true, 2) => 36.0,
        _ => 0.0,
    };
    let y = 140.0 + row as f32 * 45.0 + 19.0;
    (left + at as f32 * 24.0 + 12.0, y)
}

fn type_in(ui: &mut Ui, rows: [&str; 3], text: &str) {
    for c in text.chars() {
        tap(ui, key(rows, c));
    }
}

const BACK: (f32, f32) = (16.0, 42.0);
const SEARCH: (f32, f32) = (220.0, 294.0);
const DELETE: (f32, f32) = (222.0, 249.0);
const TO_HEBREW: (f32, f32) = (18.0, 249.0);
const TO_LATIN: (f32, f32) = (87.0, 294.0);
/// The first and the second of the best two.
const BEST: [(f32, f32); 2] = [(100.0, 80.0), (100.0, 115.0)];

fn library() -> Catalog {
    let of = [
        ("Sia", "1000 Forms of Fear", ["Chandelier", "Big Girls Cry"]),
        ("שלום חנוך", "חתונה לבנה", ["מחכים למשיח", "אדם בתוך עצמו"]),
        (
            "Porcupine Tree",
            "In Absentia",
            ["Trains", "The Sound of Muzak"],
        ),
        (
            "The Simple Signs",
            "Silent Seas",
            ["Siamese Dream of a Very Long Title", "Six"],
        ),
    ];
    let (mut artists, mut albums, mut tracks) = (Vec::new(), Vec::new(), Vec::new());
    for (id, (name, title, songs)) in (1..).zip(of) {
        artists.push(Artist {
            id,
            name: name.into(),
        });
        albums.push(Album {
            id,
            artist: id,
            title: title.into(),
            year: 2000,
            tint: [60, 120, 200],
        });
        for (n, title) in (1..).zip(songs) {
            tracks.push(Track {
                id: id * 10 + n,
                album: id,
                artist: id,
                title: title.into(),
                duration_s: 200,
                number: n,
            });
        }
    }
    Catalog::new(artists, albums, tracks, Vec::new())
}

fn typed(ui: &Ui) -> String {
    match ui.app().page() {
        Page::Keyboard(keyboard) => keyboard.text().to_string(),
        other => panic!("not the keyboard: {other:?}"),
    }
}

#[test]
fn songs_are_found_as_they_are_typed() {
    let mut failures = Vec::new();
    let mut ui = Ui::new(App::new(library(), Box::new(FakePlayer::new()))).unwrap();
    ui.set_status("9:07", 82);
    ui.advance(16);
    // The glass beside Home's title.
    check(&ui, "search_glass", &mut failures);
    tap(&mut ui, (214.0, 47.0));
    settle(&mut ui);
    check(&ui, "search_empty", &mut failures);

    type_in(&mut ui, LATIN, "si");
    assert_eq!(typed(&ui), "si");
    check(&ui, "search_best", &mut failures);

    // The key opens all of it, and back is what was typed.
    tap(&mut ui, SEARCH);
    settle(&mut ui);
    assert_eq!(ui.app().page().list().unwrap().title, "si");
    check(&ui, "search_all", &mut failures);
    tap(&mut ui, BACK);
    settle(&mut ui);
    check(&ui, "search_best", &mut failures);

    // The first of the best is an artist, who opens.
    tap(&mut ui, BEST[0]);
    settle(&mut ui);
    assert_eq!(ui.app().page().list().unwrap().title, "Sia");
    tap(&mut ui, BACK);
    settle(&mut ui);

    // Nothing has such a name.
    type_in(&mut ui, LATIN, "zz");
    check(&ui, "search_nothing", &mut failures);
    tap(&mut ui, BEST[0]);
    tap(&mut ui, SEARCH);
    assert_eq!(typed(&ui), "sizz", "there is nowhere to go");
    for _ in 0..4 {
        tap(&mut ui, DELETE);
    }
    assert_eq!(typed(&ui), "");

    // After a T an R is likely, and has some of the next T's room.
    let (r, y) = key(LATIN, 'r');
    type_in(&mut ui, LATIN, "t");
    tap(&mut ui, (r + 14.0, y));
    assert_eq!(typed(&ui), "tr");
    tap(&mut ui, DELETE);
    // Far enough on the T it is one, and the song is asked about.
    tap(&mut ui, (r + 20.0, y));
    type_in(&mut ui, LATIN, "ain");
    assert_eq!(typed(&ui), "ttain");
    let best = ui.app().best_found();
    assert_eq!(best[0].0, "Trains");
    assert_eq!(best[0].1, "Did you mean · Porcupine Tree");
    check(&ui, "search_did_you_mean", &mut failures);
    tap(&mut ui, SEARCH);
    settle(&mut ui);
    let list = ui.app().page().list().unwrap();
    assert_eq!(list.rows[list.focus].title, "Trains");
    check(&ui, "search_did_you_mean_all", &mut failures);
    tap(&mut ui, BACK);
    settle(&mut ui);
    // It plays from there as anything else.
    tap(&mut ui, BEST[0]);
    settle(&mut ui);
    assert_eq!(ui.app().now_playing().unwrap().title, "Trains");
    touch(&mut ui, Touch::Down, 120.0, 100.0);
    for y in [130.0, 160.0, 200.0] {
        touch(&mut ui, Touch::Move, 120.0, y);
    }
    touch(&mut ui, Touch::Up, 120.0, 200.0);
    settle(&mut ui);
    for _ in 0..5 {
        tap(&mut ui, DELETE);
    }
    assert_eq!(typed(&ui), "");

    // In Hebrew, from the right.
    tap(&mut ui, TO_HEBREW);
    type_in(&mut ui, HEBREW, "מחכ");
    assert_eq!(typed(&ui), "מחכ");
    check(&ui, "search_hebrew", &mut failures);
    tap(&mut ui, BEST[0]);
    settle(&mut ui);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    assert_eq!(ui.app().now_playing().unwrap().title, "מחכים למשיח");
    // Down, as it came up.
    touch(&mut ui, Touch::Down, 120.0, 100.0);
    for y in [130.0, 160.0, 200.0] {
        touch(&mut ui, Touch::Move, 120.0, y);
    }
    touch(&mut ui, Touch::Up, 120.0, 200.0);
    settle(&mut ui);
    assert_eq!(typed(&ui), "מחכ", "as it was left");
    tap(&mut ui, TO_LATIN);
    type_in(&mut ui, LATIN, "a");
    assert_eq!(typed(&ui), "מחכa");
    assert!(failures.is_empty(), "{failures:?}");
}
