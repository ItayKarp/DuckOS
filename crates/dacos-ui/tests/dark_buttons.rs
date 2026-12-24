//! Which keys work with the screen off, as chosen in Settings.
//!
//! One test: the toolkit allows one interface a process.

use std::cell::Cell;
use std::cmp::Ordering;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::rc::Rc;

use dacos_ui::{Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{
    App, Button, Command, DarkButtons, FakeClock, FakePlayer, Press, TextSize, catalog,
};

fn check(ui: &Ui, name: &str) {
    check_pixels(ui.frame(), name);
}

/// A picture as wide as the screen, however many rows it has.
fn check_pixels(pixels: &[u16], name: &str) {
    let got: Vec<u8> = pixels.iter().flat_map(|&p| rgb565_to_rgb888(p)).collect();
    let rows = pixels.len() / WIDTH;
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.png"));
    if std::env::var_os("DACOS_BLESS").is_some() {
        let file = BufWriter::new(File::create(&path).unwrap());
        let mut encoder = png::Encoder::new(file, WIDTH as u32, rows as u32);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&got).unwrap();
        return;
    }
    let file = File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut reader = png::Decoder::new(BufReader::new(file)).read_info().unwrap();
    let mut want = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut want).unwrap();
    let off = got.iter().zip(&want).filter(|(a, b)| a != b).count();
    assert_eq!(off, 0, "{name}: {off} values differ");
}

fn settle(ui: &mut Ui) {
    ui.advance(16);
    for _ in 0..100 {
        if !ui.is_animating() {
            break;
        }
        ui.advance(16);
    }
    ui.advance(16);
}

fn choose(ui: &mut Ui, title: &str) {
    let list = ui.app().page().list().unwrap();
    let row = list.rows.iter().position(|r| r.title == title);
    let row = row.unwrap_or_else(|| panic!("no row {title}"));
    loop {
        let way = match row.cmp(&ui.app().page().list().unwrap().focus) {
            Ordering::Less => Button::Previous,
            Ordering::Equal => break,
            Ordering::Greater => Button::Next,
        };
        ui.walk(way, Press::Short);
        ui.advance(16);
    }
    ui.walk(Button::Play, Press::Short);
    settle(ui);
}

fn back(ui: &mut Ui) {
    ui.walk(Button::Play, Press::Long);
    settle(ui);
}

/// As a finger sees it: no bar.
fn by_hand(ui: &mut Ui) {
    ui.touch(Touch::Down, 120.0, 40.0);
    ui.advance(16);
    ui.touch(Touch::Up, 120.0, 40.0);
    settle(ui);
}

#[test]
fn a_pocket_presses_only_what_was_chosen() {
    let kept = Rc::new(Cell::new(DarkButtons::All));
    let keep = kept.clone();
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_clock(Box::new(FakeClock::new(1_800_000_420, 0)))
        .with_text_size(Default::default(), Box::new(|_| ()))
        .with_screen_off_after(None, Box::new(|_| ()))
        .with_dark_buttons(DarkButtons::All, Box::new(move |which| keep.set(which)));
    let mut ui = Ui::new(app).unwrap();
    settle(&mut ui);
    choose(&mut ui, "Songs");
    ui.walk(Button::Play, Press::Short);
    settle(&mut ui);
    while ui.app().depth() > 1 {
        ui.command(Command::Back);
        settle(&mut ui);
    }
    choose(&mut ui, "Settings");
    choose(&mut ui, "Screen-Off Buttons");
    by_hand(&mut ui);
    check(&ui, "dark_buttons");

    let press = |ui: &mut Ui, button| {
        ui.button(button, Press::Short);
        settle(ui);
    };
    // The song, whether it plays, and the volume, after each key in the dark.
    let dark = |ui: &mut Ui| {
        press(ui, Button::Power);
        assert!(!ui.app().screen_on());
        let before = ui.app().player_state();
        press(ui, Button::Next);
        press(ui, Button::Play);
        press(ui, Button::VolumeUp);
        let after = ui.app().player_state();
        // Power works whatever was chosen, and then all the others.
        press(ui, Button::Power);
        assert!(ui.app().screen_on());
        press(ui, Button::Play);
        assert_ne!(ui.app().player_state().playing, after.playing);
        if !ui.app().player_state().playing {
            press(ui, Button::Play);
        }
        (
            before.track != after.track,
            before.playing != after.playing,
            before.volume != after.volume,
        )
    };
    assert_eq!(dark(&mut ui), (true, true, true));
    choose(&mut ui, "Volume Only");
    assert_eq!(kept.get(), DarkButtons::Volume);
    assert_eq!(dark(&mut ui), (false, false, true));
    by_hand(&mut ui);
    check(&ui, "dark_buttons_volume_only");
    choose(&mut ui, "None");
    assert_eq!(dark(&mut ui), (false, false, false));

    // The menu of the Power key opens from the dark too.
    press(&mut ui, Button::Power);
    ui.button(Button::Power, Press::Long);
    settle(&mut ui);
    assert!(ui.app().screen_on());
    ui.command(Command::Back);
    settle(&mut ui);

    // A key held since before the screen went off can still be let go of.
    let from = ui.app().player_state().position_ms;
    ui.button(Button::Next, Press::Long);
    ui.button(Button::Power, Press::Short);
    ui.button(Button::Next, Press::Repeat);
    ui.button(Button::Next, Press::Release);
    let moved = ui.app().player_state().position_ms - from;
    assert!((9_000..12_000).contains(&moved), "{moved} ms");
    press(&mut ui, Button::Power);

    back(&mut ui);
    choose(&mut ui, "Display");
    choose(&mut ui, "Text Size");
    choose(&mut ui, TextSize::Large.name());
    back(&mut ui);
    back(&mut ui);
    by_hand(&mut ui);
    check(&ui, "dark_buttons_settings_large");
    choose(&mut ui, "Screen-Off Buttons");
    by_hand(&mut ui);
    check(&ui, "dark_buttons_large");
}
