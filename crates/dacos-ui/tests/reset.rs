//! Settings, Reset Settings.
//!
//! One test: the toolkit allows one interface a process.

use std::cmp::Ordering;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use dacos_ui::{Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{
    Accent, App, Button, Command, Explained, FakeClock, FakePlayer, Press, TextSize, catalog,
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
fn a_reset_is_asked_about_said_and_seen_at_once() {
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_clock(Box::new(FakeClock::new(1_800_000_420, 0)))
        .with_version("0.5.0+23")
        .with_text_size(TextSize::Large, Box::new(|_| ()))
        .with_accent(Accent::Purple, Box::new(|_| ()))
        .with_battery_percentage(false, Box::new(|_| ()))
        .with_screen_off_after(None, Box::new(|_| ()))
        .with_power_off_after(None, Box::new(|_| ()))
        .with_reset();
    let mut ui = Ui::new(app).unwrap();
    settle(&mut ui);
    choose(&mut ui, "Settings");
    choose(&mut ui, "Reset Settings");
    by_hand(&mut ui);
    check(&ui, "reset_asked_large");
    choose(&mut ui, "Cancel");
    assert_eq!(ui.app().accent(), Accent::Purple);
    by_hand(&mut ui);
    check(&ui, "reset_before");
    choose(&mut ui, "Reset Settings");
    by_hand(&mut ui);
    ui.touch(Touch::Down, 100.0, 90.0);
    ui.advance(16);
    ui.touch(Touch::Up, 100.0, 90.0);
    settle(&mut ui);
    assert_eq!(ui.app().text_size(), TextSize::default());
    for _ in 0..40 {
        ui.advance(16);
    }
    check(&ui, "reset_said");
    // The message goes by itself.
    for _ in 0..10 {
        ui.advance(1_000);
    }
    settle(&mut ui);
    check(&ui, "reset_after");
    choose(&mut ui, "Reset Settings");
    by_hand(&mut ui);
    check(&ui, "reset_asked");
    back(&mut ui);
    by_hand(&mut ui);
    let mut y = 300.0;
    while ui.app().explained() != Some(Explained::ResetSettings) {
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
    check(&ui, "reset_explained");
}
