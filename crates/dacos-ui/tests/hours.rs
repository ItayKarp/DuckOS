//! The hours counted to 12 or to 24, wherever a time is shown.
//!
//! One test: the toolkit allows one interface a process.

use std::cell::Cell;
use std::cmp::Ordering;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::rc::Rc;

use dacos_ui::{Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::charging::{Charger, Habit};
use dacos_ui_model::clock::Hours;
use dacos_ui_model::{
    App, Button, ChargeLimit, Command, FakeClock, FakePlayer, Press, TextSize, catalog,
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

struct Plug;

impl Charger for Plug {
    fn allow(&mut self, _charging: bool) {}
}

/// What the row of a page says beside its name, or under it.
fn says(ui: &Ui, title: &str) -> String {
    let rows = &ui.app().page().list().unwrap().rows;
    let row = rows.iter().find(|r| r.title == title).unwrap();
    format!("{}{}", row.value, row.subtitle)
}

#[test]
fn hours_to_twelve_are_shown_wherever_a_time_is() {
    // 20:07 on an evening. For ten days there was music from 13:00 to 15:00.
    const DAY: u32 = 86_400;
    let midnight = 1_800_000_000 / DAY * DAY;
    let now = midnight + 20 * 3_600 + 7 * 60;
    let plays = (1..=10).map(|day| (midnight - day * DAY + 13 * 3_600, 7_200));
    let habit = Habit::of(plays, now, 0);
    let kept = Rc::new(Cell::new(Hours::TwentyFour));
    let keep = kept.clone();
    let mut clock = FakeClock::new(now, 0);
    dacos_ui_model::Clock::set_zone(&mut clock, "Europe/London");
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_clock(Box::new(clock))
        .with_hours(Hours::TwentyFour, Box::new(move |now| keep.set(now)))
        .with_text_size(Default::default(), Box::new(|_| ()))
        .with_screen_off_after(None, Box::new(|_| ()))
        .with_charge_limit(ChargeLimit::Smart, habit, Box::new(Plug), Box::new(|_| ()));
    let mut ui = Ui::new(app).unwrap();
    settle(&mut ui);
    choose(&mut ui, "Settings");
    assert_eq!(says(&ui, "Date & Time"), "20:07");
    choose(&mut ui, "Date & Time");
    assert_eq!(says(&ui, "Hour"), "20");
    by_hand(&mut ui);
    check(&ui, "hours_24");
    choose(&mut ui, "24-Hour Time");
    assert_eq!(kept.get(), Hours::Twelve);
    assert_eq!(says(&ui, "Hour"), "8 PM");
    // The status bar at once too.
    by_hand(&mut ui);
    check(&ui, "hours_12");
    choose(&mut ui, "Hour");
    by_hand(&mut ui);
    check(&ui, "hours_12_choices");
    choose(&mut ui, "12 AM");
    assert_eq!(ui.app().clock().unwrap().text().unwrap(), "0:07");
    choose(&mut ui, "Hour");
    choose(&mut ui, "8 PM");
    back(&mut ui);
    assert_eq!(says(&ui, "Date & Time"), "8:07 PM");
    by_hand(&mut ui);
    check(&ui, "hours_12_settings");
    choose(&mut ui, "Charge Limit");
    assert_eq!(says(&ui, "Smart"), "80%, full by 1 PM");
    by_hand(&mut ui);
    check(&ui, "hours_12_charge_limit");
    back(&mut ui);
    choose(&mut ui, "Display");
    choose(&mut ui, "Text Size");
    choose(&mut ui, TextSize::Large.name());
    back(&mut ui);
    back(&mut ui);
    choose(&mut ui, "Date & Time");
    by_hand(&mut ui);
    check(&ui, "hours_12_large");
    choose(&mut ui, "24-Hour Time");
    assert_eq!(kept.get(), Hours::TwentyFour);
    ui.command(Command::Back);
    settle(&mut ui);
    assert_eq!(says(&ui, "Date & Time"), "20:07");
}
