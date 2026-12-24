//! Settings, About.
//!
//! One test: the toolkit allows one interface a process.

use std::cell::Cell;
use std::cmp::Ordering;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::rc::Rc;

use dacos_ui::{Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::battery::{Charge, Gauge};
use dacos_ui_model::{App, Button, FakeClock, FakePlayer, Press, Space, TextSize, catalog};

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

struct Says(Rc<Cell<(u8, bool)>>);

impl Gauge for Says {
    fn read(&mut self) -> Option<Charge> {
        let (percent, plugged) = self.0.get();
        Some(Charge { percent, plugged })
    }
}

fn says(ui: &Ui, title: &str) -> String {
    let rows = &ui.app().page().list().unwrap().rows;
    let row = rows.iter().find(|r| r.title == title).unwrap();
    row.value.clone()
}

#[test]
fn about_says_what_there_is_and_how_full_it_is() {
    let battery = Rc::new(Cell::new((82, false)));
    let free = Rc::new(Cell::new(74_200_000_000));
    let left = free.clone();
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_clock(Box::new(FakeClock::new(1_800_000_420, 0)))
        .with_version("0.5.0+23")
        .with_text_size(Default::default(), Box::new(|_| ()))
        .with_screen_off_after(None, Box::new(|_| ()))
        .with_battery(Box::new(Says(battery.clone())))
        .with_space(Box::new(move || {
            Some(Space {
                free: left.get(),
                all: 255_800_000_000,
            })
        }));
    let mut ui = Ui::new(app).unwrap();
    settle(&mut ui);
    choose(&mut ui, "Settings");
    choose(&mut ui, "About");
    by_hand(&mut ui);
    check(&ui, "about");
    assert_eq!(says(&ui, "DACOS"), "0.5.0+23");
    assert_eq!(says(&ui, "Card"), "74 of 256 GB free");
    assert_eq!(says(&ui, "Battery"), "82%");

    // The cable goes in while it is looked at.
    battery.set((83, true));
    for _ in 0..21 {
        ui.advance(1_000);
    }
    assert_eq!(says(&ui, "Battery"), "83%, charging");
    by_hand(&mut ui);
    check(&ui, "about_charging");
    // The card is asked again the next time.
    free.set(900_000_000);
    back(&mut ui);
    choose(&mut ui, "About");
    assert_eq!(says(&ui, "Card"), "900 MB of 256 GB free");
    by_hand(&mut ui);
    check(&ui, "about_full");
    back(&mut ui);
    choose(&mut ui, "Display");
    choose(&mut ui, "Text Size");
    choose(&mut ui, TextSize::Large.name());
    back(&mut ui);
    back(&mut ui);
    choose(&mut ui, "About");
    by_hand(&mut ui);
    check(&ui, "about_large");
}
