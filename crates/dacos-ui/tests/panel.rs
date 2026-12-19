//! The tall bars and the round buttons on the pull-down panel: a drag takes a
//! bar along, and is never taken for pulling the panel up. One test function, because Slint's platform can be installed once per process.
//!
//! To accept new images after an intended change:
//! `DACOS_BLESS=1 cargo test -p dacos-ui --test panel`

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use dacos_ui::{HEIGHT, TRANSITION_MS, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{App, Button, FakeBluetooth, FakePlayer, Page, PlayMode, Press, catalog};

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

fn panel_down(ui: &Ui) -> bool {
    matches!(ui.app().page(), Page::Controls(_))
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

/// Across the middle of each bar.
const BRIGHT: f32 = 163.0;
const VOLUME: f32 = 213.0;

#[test]
fn the_bars_follow_a_finger_and_the_buttons_are_tapped() {
    let mut failures = Vec::new();
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_brightness(60)
        .with_bluetooth(Box::new(FakeBluetooth::new()));
    let mut ui = Ui::new(app).unwrap();
    ui.set_status("9:07", 82);
    ui.advance(16);
    let volume = |ui: &Ui| ui.app().player_state().volume;

    let pull = |ui: &mut Ui| {
        touch(ui, Touch::Down, 120.0, 4.0);
        touch(ui, Touch::Move, 120.0, 60.0);
        touch(ui, Touch::Move, 120.0, 170.0);
        touch(ui, Touch::Up, 120.0, 170.0);
        settle(ui);
        assert!(panel_down(ui));
    };
    // The same place on Home is no bar.
    touch(&mut ui, Touch::Down, BRIGHT, 120.0);
    touch(&mut ui, Touch::Move, BRIGHT, 80.0);
    touch(&mut ui, Touch::Up, BRIGHT, 80.0);
    for _ in 0..200 {
        ui.advance(16);
    }
    assert_eq!(ui.app().brightness(), 60);
    pull(&mut ui);
    assert_eq!(ui.app().brightness(), 60);
    let quiet = volume(&ui);
    check(&ui, "panel_nothing_loaded", &mut failures);

    // A bar does not jump to the finger, but goes as far as the finger
    // goes: 86 pixels are the whole of it. Resting on it does nothing.
    for x in [BRIGHT, VOLUME] {
        touch(&mut ui, Touch::Down, x, 40.0);
        touch(&mut ui, Touch::Move, x, 38.0);
        touch(&mut ui, Touch::Up, x, 38.0);
    }
    assert_eq!((ui.app().brightness(), volume(&ui)), (60, quiet));
    touch(&mut ui, Touch::Down, BRIGHT, 100.0);
    assert!(touch(&mut ui, Touch::Move, BRIGHT, 78.5));
    assert_eq!(ui.app().brightness(), 85);
    // Once it has hold it keeps it, wherever the finger strays, and does
    // not pull the panel up.
    touch(&mut ui, Touch::Move, VOLUME, 121.5);
    assert_eq!(ui.app().brightness(), 35);
    assert!(!ui.advance(16), "a finger at rest draws nothing");
    touch(&mut ui, Touch::Move, BRIGHT, 2.0);
    assert_eq!(ui.app().brightness(), 100);
    touch(&mut ui, Touch::Up, BRIGHT, 2.0);
    assert!(panel_down(&ui));
    assert_eq!(volume(&ui), quiet, "the other bar is left alone");
    touch(&mut ui, Touch::Down, BRIGHT, 40.0);
    touch(&mut ui, Touch::Move, BRIGHT, 150.0);
    touch(&mut ui, Touch::Up, BRIGHT, 150.0);
    assert_eq!(ui.app().brightness(), 0);

    // The volume in the same way. The bar in the status bar's place does
    // not come up for it: there is one here.
    touch(&mut ui, Touch::Down, VOLUME, 100.0);
    touch(&mut ui, Touch::Move, VOLUME, 78.5);
    assert_eq!(volume(&ui), quiet + 25);
    touch(&mut ui, Touch::Move, VOLUME, 290.0);
    assert_eq!(volume(&ui), 0);
    touch(&mut ui, Touch::Move, VOLUME, 57.0);
    touch(&mut ui, Touch::Up, VOLUME, 57.0);
    assert_eq!(volume(&ui), quiet + 50);
    assert!(!ui.volume_bar_showing());
    check(&ui, "panel_brightness_0", &mut failures);
    // The keys move it too.
    ui.button(Button::VolumeUp, Press::Short);
    ui.advance(16);
    assert_eq!(volume(&ui), quiet + 51);
    assert!(!ui.volume_bar_showing());

    // The round buttons: the play mode, and Settings. Play has nothing to
    // play yet.
    let tap = |ui: &mut Ui, x: f32, y: f32| {
        touch(ui, Touch::Down, x, y);
        touch(ui, Touch::Up, x, y);
        settle(ui);
    };
    tap(&mut ui, 98.0, 64.0);
    assert!(!ui.app().player_state().playing);
    tap(&mut ui, 42.0, 120.0);
    assert_eq!(ui.app().player_state().mode, PlayMode::Shuffle);
    tap(&mut ui, 98.0, 120.0);
    assert!(matches!(ui.app().page(), Page::List(list) if list.title == "Settings"));
    ui.button(Button::Play, Press::Long);
    settle(&mut ui);
    assert!(panel_down(&ui));
    tap(&mut ui, 120.0, 310.0);
    assert!(!panel_down(&ui));

    // With a song on, over Now Playing: pause and play.
    let songs = match ui.app().page() {
        Page::List(list) => list.rows.iter().position(|r| r.title == "Songs"),
        _ => None,
    };
    // (The first press after a touch only shows the focus.)
    for _ in 0..=songs.unwrap() {
        ui.button(Button::Next, Press::Short);
        ui.advance(16);
    }
    for _ in 0..2 {
        ui.button(Button::Play, Press::Short);
        settle(&mut ui);
    }
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    pull(&mut ui);
    touch(&mut ui, Touch::Down, BRIGHT, 150.0);
    touch(&mut ui, Touch::Move, BRIGHT, 80.0);
    touch(&mut ui, Touch::Up, BRIGHT, 80.0);
    assert!(ui.app().player_state().playing);
    check(&ui, "panel_playing", &mut failures);
    tap(&mut ui, 98.0, 64.0);
    assert!(!ui.app().player_state().playing);
    assert!(panel_down(&ui));
    // With the buttons: the first press shows the focus, on the button that
    // was tapped, and the brightness is three on.
    for _ in 0..4 {
        ui.button(Button::Next, Press::Short);
        ui.advance(16);
    }
    let before = ui.app().brightness();
    ui.button(Button::Play, Press::Short);
    ui.advance(16);
    assert_eq!(ui.app().brightness(), (before / 25 + 1) * 25);
    check(&ui, "panel_focus_on_the_brightness", &mut failures);
    assert!(failures.is_empty(), "{failures:#?}");
}
