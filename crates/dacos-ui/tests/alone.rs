//! DACOS with no other system running behind it: the battery it looks after
//! itself, and the power menu with a way to that other system.
//!
//! The pictures are in `tests/golden/`. To accept a change:
//! `DACOS_BLESS=1 cargo test -p dacos-ui --test alone`

use std::cell::Cell;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::rc::Rc;

use dacos_ui::{Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::battery::{Charge, Gauge};
use dacos_ui_model::{App, Button, Ending, FakeClock, FakePlayer, Page, Press, catalog};

struct Says(Rc<Cell<(u8, bool)>>);

impl Gauge for Says {
    fn read(&mut self) -> Option<Charge> {
        let (percent, plugged) = self.0.get();
        Some(Charge { percent, plugged })
    }
}

fn check(ui: &Ui, name: &str, failures: &mut Vec<String>) {
    check_pixels(ui.frame(), name, failures);
}

/// A picture as wide as the screen, however many rows it has.
fn check_pixels(pixels: &[u16], name: &str, failures: &mut Vec<String>) {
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
    if expected != actual {
        failures.push(name.to_string());
    }
}

fn pass(ui: &mut Ui, ms: u32) {
    for _ in 0..ms.div_ceil(16) {
        ui.advance(16);
    }
}

#[test]
fn the_battery_and_the_way_to_the_other_system() {
    let battery = Rc::new(Cell::new((34, true)));
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_clock(Box::new(FakeClock::new(1_797_715_800, 0)))
        .with_battery(Box::new(Says(battery.clone())))
        .with_stock();
    let mut ui = Ui::new(app).unwrap();
    let mut failures = Vec::new();
    pass(&mut ui, 500);
    check(&ui, "alone_charging", &mut failures);

    // The battery in each of its states: a bolt and green while it charges,
    // red at 20% and less, white from 21%.
    let rows = 24;
    let mut strip = Vec::new();
    for state in [
        (100, true),
        (85, true),
        (20, true),
        (7, true),
        (100, false),
        (85, false),
        (21, false),
        (20, false),
        (11, false),
    ] {
        battery.set(state);
        pass(&mut ui, 20_000);
        strip.extend_from_slice(&ui.frame()[..rows * WIDTH]);
    }
    check_pixels(&strip, "alone_batteries", &mut failures);

    // The power menu, and each of its buttons under a finger.
    for (y, ending) in [(250.0, None), (216.0, Some(Ending::Stock))] {
        ui.button(Button::Power, Press::Long);
        pass(&mut ui, 600);
        assert!(matches!(ui.app().page(), Page::Power(_)));
        if ending.is_none() {
            ui.button(Button::Next, Press::Short);
            ui.button(Button::Next, Press::Short);
            pass(&mut ui, 100);
            check(&ui, "alone_menu", &mut failures);
        }
        ui.touch(Touch::Down, 120.0, y);
        pass(&mut ui, 32);
        ui.touch(Touch::Up, 120.0, y);
        pass(&mut ui, 600);
        assert_eq!(ui.app().ending(), ending, "a touch at {y}");
    }
    assert!(failures.is_empty(), "golden images differ: {failures:?}");
}
