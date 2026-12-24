//! Like and hide by touch: the heart on Now Playing, held for the song's own
//! page, and a song held in a list. One test function, because Slint's
//! platform can be installed once per process.
//!
//! To accept new images after an intended change:
//! `DACOS_BLESS=1 cargo test -p dacos-ui --test taste`

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

use dacos_ui::{HEIGHT, TRANSITION_MS, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::catalog::{Album, Artist, Track};
use dacos_ui_model::{App, Button, Catalog, FakePlayer, Page, Press, Tone};

const SONGS: [&str; 4] = [
    "Paper Letters",
    "Empty Letters",
    "Last Engine",
    "Velvet Station",
];

fn catalog() -> Catalog {
    let artists = vec![Artist {
        id: 1,
        name: "Costa Verde".into(),
    }];
    let albums = vec![Album {
        id: 1,
        artist: 1,
        title: "Glass Season".into(),
        year: 2019,
        tint: [70, 130, 220],
    }];
    let tracks = SONGS
        .iter()
        .enumerate()
        .map(|(n, title)| Track {
            id: n as u32 + 1,
            album: 1,
            artist: 1,
            title: title.to_string(),
            duration_s: 222,
            number: 1001 + n as u32,
        })
        .collect();
    Catalog::new(artists, albums, tracks, Vec::new())
}

fn check(ui: &Ui, name: &str, failures: &mut Vec<String>) {
    let path: PathBuf =
        Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.png"));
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

fn settle(ui: &mut Ui) {
    ui.advance(TRANSITION_MS as u32 + 50);
    for _ in 0..300 {
        ui.advance(16);
        if !ui.is_animating() {
            return;
        }
    }
    panic!("still moving after five seconds");
}

fn tap(ui: &mut Ui, (x, y): (f32, f32)) {
    ui.touch(Touch::Down, x, y);
    ui.advance(16);
    ui.touch(Touch::Up, x, y);
    settle(ui);
}

/// A finger that rests where it is for half a second.
fn hold(ui: &mut Ui, (x, y): (f32, f32)) {
    ui.touch(Touch::Down, x, y);
    for _ in 0..32 {
        ui.advance(16);
    }
    ui.touch(Touch::Up, x, y);
    settle(ui);
}

/// The middle of a row of a list with a small title and one-line rows.
fn row(n: usize) -> (f32, f32) {
    (100.0, 24.0 + 36.0 + 44.0 * n as f32 + 22.0)
}

const HEART: (f32, f32) = (159.0, 206.0);

fn page_title(ui: &Ui) -> String {
    match ui.app().page() {
        Page::List(list) => list.title.clone(),
        Page::NowPlaying => "Now Playing".into(),
        _ => String::new(),
    }
}

fn liked(ui: &Ui) -> bool {
    ui.app().now_playing().unwrap().liked
}

#[test]
fn like_and_hide_by_touch() {
    let mut failures = Vec::new();
    let mut ui = Ui::new(App::new(catalog(), Box::new(FakePlayer::new()))).unwrap();
    ui.set_status("9:07", 82);
    ui.advance(16);
    // Albums, and the one album.
    ui.walk(Button::Next, Press::Short);
    ui.advance(16);
    ui.walk(Button::Play, Press::Short);
    settle(&mut ui);
    ui.walk(Button::Play, Press::Short);
    settle(&mut ui);
    assert_eq!(page_title(&ui), "Glass Season");

    // The first song, paused, so that the time does not change the pictures.
    tap(&mut ui, row(0));
    assert_eq!(page_title(&ui), "Now Playing");
    ui.walk(Button::Play, Press::Short);
    ui.advance(16);
    check(&ui, "taste_now", &mut failures);

    // A tap on the heart likes the song, and another takes it back.
    tap(&mut ui, HEART);
    assert!(liked(&ui));
    check(&ui, "taste_now_liked", &mut failures);
    tap(&mut ui, HEART);
    assert!(!liked(&ui));
    tap(&mut ui, HEART);

    // Held, it opens the song's page; letting go there is no tap.
    hold(&mut ui, HEART);
    assert_eq!(page_title(&ui), SONGS[0]);
    assert!(liked(&ui), "the heart was not tapped as well");
    check(&ui, "taste_menu", &mut failures);
    let Page::List(menu) = ui.app().page() else {
        panic!("the song's page is a list");
    };
    let titles: Vec<&str> = menu.rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Unlike",
            "Kind of Music",
            "Hide This Song",
            "Hide Costa Verde"
        ]
    );

    // What it is: the kinds, and for whom.
    tap(&mut ui, row(1));
    assert_eq!(page_title(&ui), "Kind of Music");
    check(&ui, "taste_kinds", &mut failures);
    tap(&mut ui, row(3));
    check(&ui, "taste_kind_for", &mut failures);
    // The rows have two lines here.
    tap(&mut ui, (100.0, 150.0));
    // On the song's page it says what it is now, and in passing.
    assert_eq!(page_title(&ui), SONGS[0]);
    check(&ui, "taste_kind_said", &mut failures);
    let of = |ui: &Ui, song| ui.app().taste().kind_of(ui.app().catalog(), song);
    assert!(
        of(&ui, 1).is_some() && of(&ui, 1) == of(&ui, 4),
        "of the artist"
    );
    for _ in 0..500 {
        ui.advance(16);
    }
    check(&ui, "taste_menu_kind", &mut failures);

    // Hidden, the song is left at once for the next.
    let Page::List(menu) = ui.app().page() else {
        panic!("the song's page is a list");
    };
    // The focus is still on what was chosen last.
    assert_eq!(menu.rows[menu.focus + 1].title, "Hide This Song");
    ui.walk(Button::Next, Press::Short);
    ui.advance(16);
    ui.walk(Button::Play, Press::Short);
    settle(&mut ui);
    assert_eq!(page_title(&ui), "Now Playing");
    assert_eq!(ui.app().player_state().track, Some(2));

    // In the album it is greyed.
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);
    assert_eq!(page_title(&ui), "Glass Season");
    let Page::List(album) = ui.app().page() else {
        panic!("an album is a list");
    };
    assert_eq!(album.rows[0].tone, Tone::Muted);
    // The buttons' focus moved off it, so that it shows.
    for _ in 0..3 {
        ui.walk(Button::Next, Press::Short);
        ui.advance(16);
    }
    check(&ui, "taste_hidden_row", &mut failures);

    // A finger that moves while it rests on a song does not open it.
    ui.touch(Touch::Down, 100.0, row(2).1);
    ui.advance(16);
    ui.touch(Touch::Move, 100.0, row(2).1 + 30.0);
    for _ in 0..32 {
        ui.advance(16);
    }
    ui.touch(Touch::Up, 100.0, row(2).1 + 30.0);
    settle(&mut ui);
    assert_eq!(page_title(&ui), "Glass Season");

    // Held, the hidden song's page shows it again.
    hold(&mut ui, row(0));
    assert_eq!(page_title(&ui), SONGS[0]);
    let Page::List(menu) = ui.app().page() else {
        panic!("the song's page is a list");
    };
    // Under Play Next, Add to Queue, Like and Kind of Music.
    assert_eq!(menu.rows[4].title, "Show This Song");
    for _ in 0..4 {
        ui.walk(Button::Next, Press::Short);
        ui.advance(16);
    }
    ui.walk(Button::Play, Press::Short);
    settle(&mut ui);
    assert_eq!(page_title(&ui), "Glass Season");
    let Page::List(album) = ui.app().page() else {
        panic!("an album is a list");
    };
    assert_eq!(album.rows[0].tone, Tone::Normal);

    // The song liked is in Liked Songs, on Home under Now Playing.
    for _ in 0..2 {
        ui.walk(Button::Play, Press::Long);
        settle(&mut ui);
    }
    let Page::List(home) = ui.app().page() else {
        panic!("Home is a list");
    };
    let titles: Vec<&str> = home.rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles[..3], ["Now Playing", "Liked Songs", "Artists"]);
    let at = home.focus;
    for _ in at..1 {
        ui.walk(Button::Next, Press::Short);
        ui.advance(16);
    }
    for _ in 1..at {
        ui.walk(Button::Previous, Press::Short);
        ui.advance(16);
    }
    ui.walk(Button::Play, Press::Short);
    settle(&mut ui);
    assert_eq!(page_title(&ui), "Liked Songs");
    let Page::List(liked) = ui.app().page() else {
        panic!("Liked Songs is a list");
    };
    assert_eq!(liked.rows.len(), 1);
    assert_eq!(liked.rows[0].title, SONGS[0]);
    check(&ui, "taste_liked_songs", &mut failures);

    assert!(failures.is_empty(), "pictures differ: {failures:?}");
}
