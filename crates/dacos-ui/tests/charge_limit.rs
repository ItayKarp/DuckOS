//! How far the battery is charged, as chosen in Settings.
//!
//! One test: the toolkit allows one interface a process.

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::rc::Rc;

use dacos_ui::{HEIGHT, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::battery::{Charge, Gauge};
use dacos_ui_model::charging::{Charger, Habit};
use dacos_ui_model::{
    App, Button, ChargeLimit, Clock, Explained, FakeClock, FakePlayer, Press, TextSize, catalog,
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

struct Says(Rc<Cell<(u8, bool)>>);

impl Gauge for Says {
    fn read(&mut self) -> Option<Charge> {
        let (percent, plugged) = self.0.get();
        Some(Charge { percent, plugged })
    }
}

struct Switch(Rc<Cell<bool>>);

impl Charger for Switch {
    fn allow(&mut self, charging: bool) {
        self.0.set(charging);
    }
}

fn back(ui: &mut Ui) {
    ui.walk(Button::Play, Press::Long);
    settle(ui);
}

/// What the row of a page says under its name, or beside it.
fn says(ui: &Ui, title: &str) -> String {
    let rows = &ui.app().page().list().unwrap().rows;
    let row = rows.iter().find(|r| r.title == title).unwrap();
    format!("{}{}", row.subtitle, row.value)
}

/// Lets the battery be read again.
fn read(ui: &mut Ui) {
    for _ in 0..21 {
        ui.advance(1_000);
    }
}

#[test]
fn the_charging_is_held_at_eighty_and_smart_says_when_it_is_full() {
    // 9:07 on a morning. For ten days there was music from 13:00 to 15:00.
    const DAY: u32 = 86_400;
    let midnight = 1_800_000_000 / DAY * DAY;
    let now = midnight + 9 * 3_600 + 7 * 60;
    let plays = (1..=10).map(|day| (midnight - day * DAY + 13 * 3_600, 7_200));
    let habit = Habit::of(plays, now, 0);
    let clock = FakeClock::new(now, 0);
    assert_eq!(clock.state().text().unwrap(), "9:07");

    let battery = Rc::new(Cell::new((82, true)));
    let charges = Rc::new(Cell::new(false));
    let kept = Rc::new(RefCell::new(Vec::new()));
    let told = kept.clone();
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_clock(Box::new(clock))
        .with_battery(Box::new(Says(battery.clone())))
        .with_text_size(Default::default(), Box::new(|_| ()))
        .with_adventurousness(Default::default(), Box::new(|_| ()))
        .with_screen_off_after(None, Box::new(|_| ()))
        .with_charge_limit(
            ChargeLimit::Off,
            habit,
            Box::new(Switch(charges.clone())),
            Box::new(move |limit| told.borrow_mut().push(limit)),
        );
    let mut ui = Ui::new(app).unwrap();
    settle(&mut ui);
    assert!(charges.get(), "nothing was chosen");
    choose(&mut ui, "Settings");
    assert_eq!(says(&ui, "Charge Limit"), "Off");

    // Chosen above 80%, it holds at once.
    choose(&mut ui, "Charge Limit");
    choose(&mut ui, "80%");
    assert!(!charges.get());
    check(&ui, "charge_limit_80");
    battery.set((74, true));
    read(&mut ui);
    assert!(charges.get());

    choose(&mut ui, "Smart");
    assert_eq!(says(&ui, "Smart"), "80%, full by 13:00");
    check(&ui, "charge_limit_smart");
    battery.set((80, true));
    read(&mut ui);
    assert!(!charges.get(), "it is long until 13:00");
    // From 10:30 on.
    for _ in 0..83 * 3 {
        ui.advance(20_000);
    }
    assert!(charges.get());
    assert_eq!(*kept.borrow(), [ChargeLimit::Eighty, ChargeLimit::Smart]);

    back(&mut ui);
    assert_eq!(says(&ui, "Charge Limit"), "Smart");
    ui.touch(Touch::Down, 120.0, 40.0);
    ui.advance(16);
    ui.touch(Touch::Up, 120.0, 40.0);
    settle(&mut ui);
    check(&ui, "charge_limit_settings");
    // Its row, held.
    for y in (65..310).step_by(20) {
        ui.touch(Touch::Down, 60.0, y as f32);
        for _ in 0..32 {
            ui.advance(16);
        }
        if ui.app().explained().is_some() {
            ui.touch(Touch::Up, 60.0, y as f32);
            settle(&mut ui);
            if ui.app().explained() == Some(Explained::ChargeLimit) {
                break;
            }
            back(&mut ui);
        } else {
            ui.touch(Touch::Move, 60.0, 30.0);
            ui.touch(Touch::Up, 60.0, 30.0);
            settle(&mut ui);
        }
    }
    assert_eq!(ui.app().explained(), Some(Explained::ChargeLimit));
    check(&ui, "charge_limit_explained");
    // The panel leaves the top third free: the page is still dimmed there.
    let row = |y: usize| ui.frame()[y * WIDTH + 18];
    assert_ne!(row(108), row(HEIGHT - 1), "it is too long");
    back(&mut ui);

    // The same with large text.
    choose(&mut ui, "Display");
    choose(&mut ui, "Text Size");
    choose(&mut ui, TextSize::Large.name());
    back(&mut ui);
    back(&mut ui);
    choose(&mut ui, "Charge Limit");
    check(&ui, "charge_limit_large");
}
