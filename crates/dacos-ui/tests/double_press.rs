//! Settings, Double Press: what Play does, pressed twice.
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
    App, Button, Command, DoublePress, Explained, FakeClock, FakePlayer, Press, TextSize, catalog,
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

/// Play, pressed twice with a fifth of a second between.
fn twice(ui: &mut Ui) {
    ui.button(Button::Play, Press::Short);
    for _ in 0..12 {
        ui.advance(16);
    }
    ui.button(Button::Play, Press::Short);
}

#[test]
fn play_pressed_twice_does_what_was_chosen_and_says_it() {
    let kept = Rc::new(Cell::new(DoublePress::Off));
    let keep = kept.clone();
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_clock(Box::new(FakeClock::new(1_800_000_420, 0)))
        .with_version("0.5.0+23")
        .with_text_size(TextSize::default(), Box::new(|_| ()))
        .with_screen_off_after(None, Box::new(|_| ()))
        .with_dark_buttons(Default::default(), Box::new(|_| ()))
        .with_double_press(DoublePress::Off, Box::new(move |which| keep.set(which)));
    let mut ui = Ui::new(app).unwrap();
    settle(&mut ui);
    choose(&mut ui, "Songs");
    ui.walk(Button::Play, Press::Short);
    settle(&mut ui);
    while ui.app().depth() > 1 {
        back(&mut ui);
    }
    choose(&mut ui, "Settings");

    // Off, each press acts at once.
    ui.button(Button::Play, Press::Short);
    assert!(!ui.app().player_state().playing);
    ui.button(Button::Play, Press::Short);
    assert!(ui.app().player_state().playing);

    choose(&mut ui, "Double Press");
    choose(&mut ui, "Like Song");
    assert_eq!(kept.get(), DoublePress::Like);
    by_hand(&mut ui);
    check(&ui, "double_press");
    back(&mut ui);
    by_hand(&mut ui);
    check(&ui, "double_press_row");

    twice(&mut ui);
    for _ in 0..60 {
        ui.advance(16);
    }
    assert!(ui.app().player_state().playing);
    assert!(ui.app().now_playing().unwrap().liked);
    check(&ui, "double_press_liked");
    for _ in 0..10 {
        ui.advance(1_000);
    }

    // Once, it pauses when no second press has come.
    ui.button(Button::Play, Press::Short);
    ui.advance(16);
    assert!(ui.app().player_state().playing);
    for _ in 0..30 {
        ui.advance(16);
    }
    assert!(!ui.app().player_state().playing);
    ui.button(Button::Play, Press::Short);
    for _ in 0..30 {
        ui.advance(16);
    }
    assert!(ui.app().player_state().playing);

    // In the dark too, where the screen stays off.
    choose(&mut ui, "Double Press");
    choose(&mut ui, "Shuffle");
    ui.button(Button::Power, Press::Short);
    settle(&mut ui);
    let before = ui.app().player_state().mode;
    twice(&mut ui);
    settle(&mut ui);
    assert!(!ui.app().screen_on());
    assert_ne!(ui.app().player_state().mode, before);
    ui.button(Button::Power, Press::Short);
    settle(&mut ui);
    by_hand(&mut ui);
    twice(&mut ui);
    twice(&mut ui);
    for _ in 0..60 {
        ui.advance(16);
    }
    check(&ui, "double_press_shuffle");
    for _ in 0..10 {
        ui.advance(1_000);
    }
    back(&mut ui);
    by_hand(&mut ui);
    let mut y = 300.0;
    while ui.app().explained() != Some(Explained::DoublePress) {
        assert!(y > 70.0, "no finger found it");
        if ui.app().explained().is_some() {
            ui.command(Command::Back);
            settle(&mut ui);
        }
        ui.touch(Touch::Down, 60.0, y);
        for _ in 0..32 {
            ui.advance(16);
        }
        if ui.app().explained().is_none() {
            // It is not to be a tap.
            ui.touch(Touch::Move, 60.0, y - 30.0);
            ui.touch(Touch::Up, 60.0, y - 30.0);
        } else {
            ui.touch(Touch::Up, 60.0, y);
        }
        settle(&mut ui);
        y -= 20.0;
    }
    check(&ui, "double_press_explained");
    ui.command(Command::Back);
    settle(&mut ui);
}
