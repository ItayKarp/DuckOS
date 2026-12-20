//! The volume bar: it takes the status bar's place when a volume key is
//! pressed, follows the volume, and goes away by itself. And the volume in
//! the status bar: a speaker with the exact number beside it.
//!
//! The picture is in `tests/golden/`. To accept a change:
//! `DACOS_BLESS=1 cargo test -p dacos-ui --test volume`
//!
//! One test function, because Slint's platform can be installed once per
//! process.

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use dacos_ui::{Ui, VOLUME_BAR_MS, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{App, Button, Command, FakePlayer, Press, catalog};

/// The rows the status bar and the volume bar share.
const BAR_ROWS: usize = 24;

fn bar(ui: &Ui) -> Vec<u16> {
    ui.frame()[..BAR_ROWS * WIDTH].to_vec()
}

fn below(ui: &Ui) -> Vec<u16> {
    ui.frame()[BAR_ROWS * WIDTH..].to_vec()
}

/// How many pixels of the bar's track are lit, on the row through its middle.
fn lit(ui: &Ui) -> usize {
    let row = &ui.frame()[(BAR_ROWS / 2) * WIDTH..(BAR_ROWS / 2 + 1) * WIDTH];
    // Between the loudspeaker and the number. Bright is the filled part.
    row[32..200]
        .iter()
        .filter(|&&p| (p >> 5) & 0x3F > 50)
        .count()
}

fn press(ui: &mut Ui, button: Button) {
    ui.button(button, Press::Short);
    ui.advance(16);
}

/// Turns the volume to `level` with its keys, and waits until the volume bar
/// is gone and the status bar back.
fn turn_to(ui: &mut Ui, level: u8) {
    while ui.app().player_state().volume < level {
        press(ui, Button::VolumeUp);
    }
    while ui.app().player_state().volume > level {
        press(ui, Button::VolumeDown);
    }
    ui.advance(VOLUME_BAR_MS as u32 + 200);
    assert!(!ui.volume_bar_showing());
    ui.advance(300);
    ui.advance(16);
}

fn check_pixels(pixels: &[u16], name: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.png"));
    let rows = pixels.len() / WIDTH;
    let actual: Vec<u8> = pixels.iter().flat_map(|&p| rgb565_to_rgb888(p)).collect();
    if std::env::var_os("DACOS_BLESS").is_some() {
        let file = BufWriter::new(File::create(&path).unwrap());
        let mut encoder = png::Encoder::new(file, WIDTH as u32, rows as u32);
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
    assert!(expected == actual, "the golden image {name} differs");
}

#[test]
fn the_volume_bar_shows_follows_and_leaves() {
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()));
    let mut ui = Ui::new(app).unwrap();
    ui.set_status("9:07", 82);
    ui.advance(16);
    assert!(!ui.volume_bar_showing(), "nothing to show at the start");
    let status = bar(&ui);
    let rest = below(&ui);

    // One press up: the bar takes the status bar's place.
    let before = ui.app().player_state().volume;
    press(&mut ui, Button::VolumeUp);
    assert!(ui.app().player_state().volume > before);
    assert!(ui.volume_bar_showing());
    ui.advance(200);
    ui.advance(16);
    assert_ne!(bar(&ui), status, "the bar is drawn");
    assert_eq!(below(&ui), rest, "and nothing below it moved");
    let at_first = lit(&ui);
    assert!(at_first > 40, "about two fifths of the track: {at_first}");

    // Louder: more of it is lit. Quieter: less.
    for _ in 0..10 {
        press(&mut ui, Button::VolumeUp);
    }
    let louder = lit(&ui);
    assert!(louder > at_first + 12, "{louder} against {at_first}");
    for _ in 0..20 {
        press(&mut ui, Button::VolumeDown);
    }
    let quieter = lit(&ui);
    assert!(quieter + 12 < at_first, "{quieter} against {at_first}");

    // It stays while the keys are in use: each press starts its time again.
    ui.advance(VOLUME_BAR_MS as u32 - 100);
    assert!(ui.volume_bar_showing());
    press(&mut ui, Button::VolumeUp);
    ui.advance(VOLUME_BAR_MS as u32 - 100);
    assert!(
        ui.volume_bar_showing(),
        "the last press restarted the clock"
    );

    // Then it goes, and the status bar is back, with the new volume in it.
    ui.advance(200);
    assert!(!ui.volume_bar_showing());
    ui.advance(300);
    ui.advance(16);
    assert_ne!(bar(&ui), status, "the status bar says the new volume");
    assert_eq!(below(&ui), rest);

    // The same volume again is the same bar again, whatever was shown between.
    // (Not compared with the very first one: there the clock came and moved
    // the speaker, and the renderer drew one column of its edge twice.)
    turn_to(&mut ui, before);
    let again = bar(&ui);
    turn_to(&mut ui, 100);
    assert_ne!(bar(&ui), again);
    turn_to(&mut ui, before);
    assert!(bar(&ui) == again, "the same volume looks the same");

    // Silent, quiet, up to a half, over a half, and full.
    let mut strip = Vec::new();
    for level in [0, 7, 50, 51, 100] {
        turn_to(&mut ui, level);
        strip.extend(bar(&ui));
    }
    check_pixels(&strip, "volume_marks");

    // At the top it is full, and a press there still shows it.
    for _ in 0..100 {
        press(&mut ui, Button::VolumeUp);
    }
    assert_eq!(ui.app().player_state().volume, 100);
    let full = lit(&ui);
    ui.advance(VOLUME_BAR_MS as u32 + 200);
    assert!(!ui.volume_bar_showing());
    press(&mut ui, Button::VolumeUp);
    assert!(
        ui.volume_bar_showing(),
        "a press at the top shows where it is"
    );
    ui.advance(200);
    ui.advance(16);
    assert_eq!(lit(&ui), full);
    assert!(full > 160, "the whole track: {full}");

    // At the bottom none of it is lit.
    for _ in 0..110 {
        press(&mut ui, Button::VolumeDown);
    }
    ui.advance(16);
    assert_eq!(ui.app().player_state().volume, 0);
    assert_eq!(lit(&ui), 0);
    ui.advance(VOLUME_BAR_MS as u32 + 200);

    // With the screen off the volume still changes, and no bar is waiting
    // when the screen comes back.
    ui.command(Command::ToggleScreen);
    ui.advance(16);
    press(&mut ui, Button::VolumeUp);
    assert!(ui.app().player_state().volume > 0);
    assert!(!ui.volume_bar_showing());
    ui.command(Command::ToggleScreen);
    ui.advance(16);
    assert!(!ui.volume_bar_showing());
}
