//! The battery with its figure and without, as chosen in Settings, Display.
//!
//! One test: the toolkit allows one interface a process.

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::rc::Rc;

use dacos_ui::{Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::battery::{Charge, Gauge};
use dacos_ui_model::{App, Button, Command, FakePlayer, Press, Switch, catalog};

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

#[test]
fn the_battery_goes_without_its_figure() {
    let battery = Rc::new(Cell::new((82, false)));
    let kept = Rc::new(RefCell::new(Vec::new()));
    let told = kept.clone();
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_battery(Box::new(Says(battery.clone())))
        .with_battery_percentage(true, Box::new(move |on| told.borrow_mut().push(on)))
        .with_text_size(Default::default(), Box::new(|_| ()))
        .with_accent(Default::default(), Box::new(|_| ()))
        .with_song_staying(true, Box::new(|_| ()))
        .with_screen_off_after(None, Box::new(|_| ()));
    let mut ui = Ui::new(app).unwrap();
    settle(&mut ui);
    choose(&mut ui, "Settings");
    choose(&mut ui, "Display");
    let with = ui.frame().to_vec();
    let rows = |ui: &Ui| ui.app().page().list().unwrap().rows.clone();
    let row = rows(&ui).iter().position(|r| r.title == "Battery Percent");
    let row = row.unwrap();
    assert_eq!(rows(&ui)[row].switch, Some(Switch::On));

    choose(&mut ui, "Battery Percent");
    assert_eq!(rows(&ui)[row].switch, Some(Switch::Off));
    check(&ui, "battery_percentage_off");

    // Each of its states, one under the other: red at 20% and less, green
    // with a bolt while it charges.
    const BAR: usize = 24;
    let mut strip = Vec::new();
    for state in [
        (100, false),
        (82, false),
        (50, false),
        (21, false),
        (20, false),
        (5, false),
        (0, false),
        (100, true),
        (50, true),
        (5, true),
    ] {
        battery.set(state);
        for _ in 0..1_250 {
            ui.advance(16);
        }
        strip.extend_from_slice(&ui.frame()[..BAR * WIDTH]);
    }
    check_pixels(&strip, "battery_percentage_off_states");

    // And back, just as it was.
    battery.set((82, false));
    for _ in 0..1_250 {
        ui.advance(16);
    }
    choose(&mut ui, "Battery Percent");
    assert!(ui.frame()[..BAR * WIDTH] == with[..BAR * WIDTH]);
    assert_eq!(*kept.borrow(), [false, true]);

    // On the song that stays on a dark screen too.
    choose(&mut ui, "Battery Percent");
    for _ in 0..2 {
        ui.walk(Button::Play, Press::Long);
        settle(&mut ui);
    }
    choose(&mut ui, "Songs");
    ui.walk(Button::Play, Press::Short);
    settle(&mut ui);
    check(&ui, "battery_percentage_off_now_playing");
    ui.command(Command::ToggleScreen);
    for _ in 0..60 {
        ui.advance(16);
    }
    check(&ui, "battery_percentage_off_song");
}
