//! Date & Time: the status bar's clock, the pages that set it, and lists that
//! open on what is taken. One test function, because only one interface can
//! exist at a time.
//!
//! The pictures are in `tests/golden/`. To accept a change:
//! `DACOS_BLESS=1 cargo test -p dacos-ui --test clock`

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use dacos_ui::{HEIGHT, TRANSITION_MS, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{App, Button, FakeClock, FakePlayer, Page, Press, catalog};

fn settle(ui: &mut Ui) {
    ui.advance(TRANSITION_MS as u32 + 50);
    ui.advance(16);
    ui.advance(16);
    assert!(!ui.is_animating());
}

fn touch(ui: &mut Ui, kind: Touch, x: f32, y: f32) -> bool {
    ui.touch(kind, x, y);
    ui.advance(16)
}

fn check(ui: &Ui, name: &str, failures: &mut Vec<String>) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.png"));
    let actual: Vec<u8> = ui
        .frame()
        .iter()
        .flat_map(|&p| rgb565_to_rgb888(p))
        .collect();
    if std::env::var_os("DACOS_BLESS").is_some() {
        let file = BufWriter::new(File::create(&path).unwrap());
        let mut encoder = png::Encoder::new(file, WIDTH as u32, HEIGHT as u32);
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

#[test]
fn the_time_is_shown_set_and_kept_up() {
    let mut failures = Vec::new();
    // What the player's clock read before it was ever set.
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_clock(Box::new(FakeClock::new(1_583_178_083, 2 * 3600)));
    let mut ui = Ui::new(app).unwrap();
    ui.set_battery(82);
    ui.advance(16);

    let row = |ui: &Ui, title: &str| match ui.app().page() {
        Page::List(list) => list.rows.iter().position(|r| r.title == title),
        _ => None,
    };
    let choose = |ui: &mut Ui, title: &str| {
        let wanted = row(ui, title).expect(title);
        let Page::List(list) = ui.app().page() else {
            panic!("a list")
        };
        let focus = list.focus;
        let way = if wanted > focus {
            Button::Next
        } else {
            Button::Previous
        };
        // The first press after a touch only shows the focus: there is none
        // here.
        for _ in 0..wanted.abs_diff(focus) {
            ui.button(way, Press::Short);
            ui.advance(16);
        }
        ui.button(Button::Play, Press::Short);
        settle(ui);
    };
    choose(&mut ui, "Settings");
    check(&ui, "clock_settings_not_set", &mut failures);
    choose(&mut ui, "Date & Time");
    for (part, value) in [
        ("Year", "2026"),
        ("Month", "December"),
        ("Day", "19"),
        ("Hour", "20"),
        ("Minute", "15"),
    ] {
        choose(&mut ui, part);
        choose(&mut ui, value);
    }
    choose(&mut ui, "Time Zone");
    check(&ui, "clock_regions", &mut failures);
    choose(&mut ui, "Asia");
    choose(&mut ui, "Jerusalem");
    check(&ui, "clock_date_and_time", &mut failures);

    // With a finger, which shows no focus, a list still opens on what is
    // taken: the fifth row under the title is the hour.
    touch(&mut ui, Touch::Down, 100.0, 64.0 + 4.5 * 44.0);
    touch(&mut ui, Touch::Up, 100.0, 64.0 + 4.5 * 44.0);
    settle(&mut ui);
    check(&ui, "clock_hours", &mut failures);
    ui.button(Button::Play, Press::Long);
    settle(&mut ui);

    // A minute goes by on its own, and nothing is drawn until it does.
    let before = ui.app().clock().unwrap().utc;
    let mut drawn = 0;
    while ui.app().clock().unwrap().utc == before {
        drawn = usize::from(ui.advance(500));
    }
    assert_eq!(drawn, 1, "the new minute is drawn");
    assert!(!ui.advance(500), "and then nothing is");
    assert!(failures.is_empty(), "{failures:#?}");
}
