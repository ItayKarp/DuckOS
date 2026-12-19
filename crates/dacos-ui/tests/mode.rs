//! The play mode's button, on Now Playing and on the mini player, and names
//! too long for their place, which scroll. One test function, because
//! Slint's platform can be installed once per process.
//!
//! To accept new images after an intended change:
//! `DACOS_BLESS=1 cargo test -p dacos-ui --test mode`

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

use dacos_ui::{
    HEIGHT, MODE_NAME_MS, SCROLL_PIXEL_MS, SCROLL_REST_MS, TRANSITION_MS, Touch, Ui, WIDTH,
    rgb565_to_rgb888,
};
use dacos_ui_model::catalog::{Album, Artist, Track};
use dacos_ui_model::{App, Button, Catalog, FakePlayer, Page, PlayMode, Press};

const TITLES: [&str; 3] = [
    "Yellow",
    "The Night We Walked Home Along the River",
    "שיר ארוך מאוד שלא נכנס בשורה אחת",
];

fn catalog() -> Catalog {
    let artists = vec![Artist {
        id: 1,
        name: "Coldplay".into(),
    }];
    let albums = vec![Album {
        id: 1,
        artist: 1,
        title: "Parachutes".into(),
        year: 2000,
        tint: [200, 120, 60],
    }];
    let tracks = TITLES
        .iter()
        .enumerate()
        .map(|(n, title)| Track {
            id: n as u32 + 1,
            album: 1,
            artist: 1,
            title: title.to_string(),
            duration_s: 200,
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
    ui.advance(16);
    assert!(!ui.is_animating());
}

fn tap(ui: &mut Ui, x: f32, y: f32) {
    ui.touch(Touch::Down, x, y);
    ui.advance(16);
    ui.touch(Touch::Up, x, y);
    ui.advance(16);
}

fn mode(ui: &Ui) -> PlayMode {
    ui.app().player_state().mode
}

/// Lets `ms` pass a frame at a time; how many of the frames changed.
fn frames_changed(ui: &mut Ui, ms: u64) -> usize {
    (0..ms / 10).filter(|_| ui.advance(10)).count()
}

/// The rows the title of Now Playing is in, from its left edge to the block.
fn title(ui: &Ui) -> Vec<u16> {
    let rows = ui.frame().as_chunks::<WIDTH>().0;
    rows[189..208]
        .iter()
        .flat_map(|r| r[12..166].to_vec())
        .collect()
}

#[test]
fn the_mode_button_and_names_that_scroll() {
    let mut failures = Vec::new();
    let mut ui = Ui::new(App::new(catalog(), Box::new(FakePlayer::new()))).unwrap();
    ui.set_status("9:07", 82);
    ui.advance(16);
    for _ in 0..2 {
        ui.button(Button::Next, Press::Short);
        ui.advance(16);
    }
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    // Into Songs, and the one called Yellow.
    let Page::List(songs) = ui.app().page() else {
        panic!("Songs is a list");
    };
    let yellow = songs.rows.iter().position(|r| r.title == "Yellow").unwrap();
    for _ in 0..yellow {
        ui.button(Button::Next, Press::Short);
        ui.advance(16);
    }
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    // Paused, so that the time does not change the pictures.
    ui.button(Button::Play, Press::Short);
    ui.advance(16);
    check(&ui, "mode_now_in_order", &mut failures);
    assert_eq!(
        frames_changed(&mut ui, 10_000),
        0,
        "a name that fits is still"
    );

    // Each tap is a step, says what it is, and the line comes back.
    let before = ui.frame().to_vec();
    for (name, is) in [
        ("shuffle", PlayMode::Shuffle),
        ("loop", PlayMode::Loop),
        ("loop_one", PlayMode::LoopOne),
    ] {
        tap(&mut ui, 201.0, 205.0);
        assert_eq!(mode(&ui), is);
        check(&ui, &format!("mode_now_{name}_said"), &mut failures);
        ui.advance(MODE_NAME_MS as u32);
        check(&ui, &format!("mode_now_{name}"), &mut failures);
    }
    tap(&mut ui, 236.0, 178.0);
    assert_eq!(mode(&ui), PlayMode::InOrder, "the touch area is larger");
    ui.advance(MODE_NAME_MS as u32);
    assert_eq!(ui.frame(), before, "all as it was");
    let track = ui.app().player_state().track;
    assert_eq!(*ui.app().page(), Page::NowPlaying);

    // The same on the mini player, where it neither pauses nor opens.
    ui.button(Button::Play, Press::Long);
    settle(&mut ui);
    check(&ui, "mode_mini_in_order", &mut failures);
    tap(&mut ui, 169.0, 291.0);
    assert_eq!(mode(&ui), PlayMode::Shuffle);
    check(&ui, "mode_mini_shuffle_said", &mut failures);
    ui.advance(MODE_NAME_MS as u32);
    check(&ui, "mode_mini_shuffle", &mut failures);
    for _ in 0..3 {
        tap(&mut ui, 169.0, 291.0);
    }
    assert_eq!(mode(&ui), PlayMode::InOrder);
    assert!(matches!(ui.app().page(), Page::List(_)));
    assert!(!ui.app().player_state().playing);
    assert_eq!(ui.app().player_state().track, track);
    tap(&mut ui, 211.0, 291.0);
    assert!(
        ui.app().player_state().playing,
        "play is still where it was"
    );
    tap(&mut ui, 211.0, 291.0);
    ui.advance(MODE_NAME_MS as u32);

    // A name that is too long: a rest, then a pixel at a time.
    let row = |ui: &Ui, title: &str| {
        let Page::List(songs) = ui.app().page() else {
            panic!("Songs is a list");
        };
        songs.rows.iter().position(|r| r.title == title).unwrap()
    };
    let y = |row: usize| 56.0 + 54.0 * row as f32 + 27.0;
    for (which, name) in [(1, "english"), (2, "hebrew")] {
        let at = row(&ui, TITLES[which]);
        tap(&mut ui, 100.0, y(at));
        settle(&mut ui);
        assert_eq!(*ui.app().page(), Page::NowPlaying);
        let begins = title(&ui);
        check(
            &ui,
            &format!("scroll_now_{name}_at_its_beginning"),
            &mut failures,
        );
        ui.advance(SCROLL_REST_MS as u32 - 400);
        assert_eq!(title(&ui), begins, "it rests first");
        // Then a pixel, each time it is due and not more often. The time
        // beside the bar changes once a second as well.
        ui.advance(800);
        let changed = frames_changed(&mut ui, 1_000);
        let due = (1_000 / SCROLL_PIXEL_MS) as usize;
        assert!((due..=due + 3).contains(&changed), "{changed} frames");
        assert_ne!(title(&ui), begins);
        assert!(!ui.is_animating(), "nothing waits for it");
        ui.advance(SCROLL_PIXEL_MS as u32 * 60);
        // Pausing lets it finish its round, and then all is still.
        ui.button(Button::Play, Press::Short);
        ui.advance(16);
        check(&ui, &format!("scroll_now_{name}_on_its_way"), &mut failures);
        for _ in 0..3_000 {
            ui.advance(10);
            if title(&ui) == begins {
                break;
            }
        }
        assert_eq!(title(&ui), begins, "it came round");
        assert_eq!(frames_changed(&mut ui, 10_000), 0);

        // On the mini player too.
        ui.button(Button::Play, Press::Short);
        ui.advance(16);
        ui.button(Button::Play, Press::Long);
        settle(&mut ui);
        ui.advance(SCROLL_REST_MS as u32 + SCROLL_PIXEL_MS as u32 * 50);
        check(&ui, &format!("scroll_mini_{name}"), &mut failures);
        ui.button(Button::Next, Press::Short);
        ui.advance(16);
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
