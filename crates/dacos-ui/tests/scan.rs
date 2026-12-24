//! Settings, Scan for Songs.
//!
//! One test: the toolkit allows one interface a process.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::rc::Rc;

use dacos_ui::{Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{
    App, Arrival, Arrivals, Button, FakeClock, FakePlayer, Found, Looked, Press, TextSize, catalog,
};

/// A card that has been looked through when the test says so.
#[derive(Clone, Default)]
struct Card(Rc<RefCell<Option<Looked>>>);

impl Arrivals for Card {
    fn take(&mut self) -> Option<Arrival> {
        None
    }
    fn can_look(&self) -> bool {
        true
    }
    fn looked(&mut self) -> Option<Looked> {
        self.0.borrow_mut().take()
    }
}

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

/// As a finger sees it: no bar.
fn by_hand(ui: &mut Ui) {
    ui.touch(Touch::Down, 120.0, 40.0);
    ui.advance(16);
    ui.touch(Touch::Up, 120.0, 40.0);
    settle(ui);
}

/// Scans, and the message is there when it is over.
fn scan(ui: &mut Ui, card: &Card, looked: Looked) {
    choose(ui, "Scan for Songs");
    by_hand(ui);
    *card.0.borrow_mut() = Some(looked);
    for _ in 0..60 {
        ui.advance(16);
    }
}

fn message_goes(ui: &mut Ui) {
    for _ in 0..10 {
        ui.advance(1_000);
    }
    settle(ui);
}

#[test]
fn a_scan_is_seen_to_go_on_and_says_what_it_found() {
    let card = Card::default();
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_clock(Box::new(FakeClock::new(1_800_000_420, 0)))
        .with_version("0.5.0+23")
        .with_text_size(TextSize::default(), Box::new(|_| ()))
        .with_screen_off_after(None, Box::new(|_| ()))
        .with_power_off_after(None, Box::new(|_| ()))
        .with_arrivals(Box::new(card.clone()));
    let mut ui = Ui::new(app).unwrap();
    settle(&mut ui);
    choose(&mut ui, "Settings");
    choose(&mut ui, "Scan for Songs");
    by_hand(&mut ui);
    check(&ui, "scan_going_on");
    *card.0.borrow_mut() = Some(Looked::Found(Found {
        new: 12,
        ..Found::default()
    }));
    for _ in 0..60 {
        ui.advance(16);
    }
    check(&ui, "scan_found");
    message_goes(&mut ui);
    check(&ui, "scan_row");
    scan(&mut ui, &card, Looked::Found(Found::default()));
    check(&ui, "scan_nothing");
    message_goes(&mut ui);
    let changed = Found {
        changed: 1,
        ..Found::default()
    };
    scan(&mut ui, &card, Looked::Found(changed));
    check(&ui, "scan_changed");
    message_goes(&mut ui);
    scan(&mut ui, &card, Looked::Locked);
    check(&ui, "scan_failed");
}
