//! The screen that goes off by itself, the page where that is set, and the
//! menu to power off.
//!
//! One test: the toolkit allows one interface a process.

use std::cmp::Ordering;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use dacos_ui::{HEIGHT, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{App, Button, Ending, FakePlayer, Page, Press, catalog};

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
    let length = reader.next_frame(&mut expected).unwrap().buffer_size();
    if expected[..length] != actual {
        failures.push(name.to_string());
    }
}

fn settle(ui: &mut Ui) {
    for _ in 0..40 {
        ui.advance(16);
    }
}

fn tap(ui: &mut Ui, x: f32, y: f32) {
    ui.touch(Touch::Down, x, y);
    ui.advance(16);
    ui.touch(Touch::Up, x, y);
    settle(ui);
}

fn choose(ui: &mut Ui, title: &str) {
    for _ in 0..30 {
        let list = ui.app().page().list().unwrap();
        let wanted = list.rows.iter().position(|r| r.title == title);
        let way = match wanted.expect(title).cmp(&list.focus) {
            Ordering::Less => Button::Previous,
            Ordering::Equal => break,
            Ordering::Greater => Button::Next,
        };
        ui.walk(way, Press::Short);
    }
    ui.walk(Button::Play, Press::Short);
    settle(ui);
}

fn on_the_menu(ui: &Ui) -> bool {
    matches!(ui.app().page(), Page::Power(_))
}

#[test]
fn the_screen_goes_off_by_itself_and_power_is_asked_about() {
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_adventurousness(Default::default(), Box::new(|_| ()))
        .with_volume_limit(100, Box::new(|_| ()))
        .with_start_volume(Some(25), Box::new(|_| ()))
        .with_dac_filter(Default::default(), Box::new(|_| ()))
        .with_nos(false, Box::new(|_| ()))
        .with_screen_off_after(Some(30), Box::new(|_| ()));
    let mut ui = Ui::new(app).unwrap();
    ui.set_status("9:07", 82);
    settle(&mut ui);
    let mut failures = Vec::new();

    // Left alone it goes off. A finger that rests on it keeps it on.
    ui.advance(29_000);
    assert!(ui.app().screen_on() && ui.app().dimmed());
    ui.advance(1_000);
    assert!(!ui.app().screen_on());
    ui.button(Button::Power, Press::Short);
    settle(&mut ui);
    ui.touch(Touch::Down, 120.0, 200.0);
    for _ in 0..60 {
        ui.advance(1_000);
    }
    assert!(ui.app().screen_on());
    ui.touch(Touch::Up, 120.0, 200.0);
    settle(&mut ui);
    while ui.app().depth() > 1 {
        ui.walk(Button::Play, Press::Long);
        settle(&mut ui);
    }

    // Where it is set.
    choose(&mut ui, "Settings");
    choose(&mut ui, "Display");
    check(&ui, "power_display", &mut failures);
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);
    check(&ui, "settings", &mut failures);
    choose(&mut ui, "Adventurousness");
    check(&ui, "settings_adventurousness", &mut failures);
    choose(&mut ui, "Familiar");
    ui.walk(Button::Next, Press::Short);
    settle(&mut ui);
    check(&ui, "settings_adventurousness_chosen", &mut failures);
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);
    choose(&mut ui, "Sound");
    check(&ui, "settings_sound", &mut failures);
    choose(&mut ui, "Volume Limit");
    choose(&mut ui, "30");
    // As a finger sees it, and once the volume bar is gone: it was at 40.
    tap(&mut ui, 120.0, 40.0);
    for _ in 0..100 {
        ui.advance(16);
    }
    assert_eq!(ui.app().player_state().volume, 30);
    check(&ui, "settings_volume_limit", &mut failures);
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);
    choose(&mut ui, "Starting Volume");
    tap(&mut ui, 120.0, 40.0);
    check(&ui, "settings_starting_volume", &mut failures);
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);
    choose(&mut ui, "DAC Filter");
    // As a finger sees it: no bar.
    ui.touch(Touch::Down, 120.0, 40.0);
    ui.touch(Touch::Up, 120.0, 40.0);
    settle(&mut ui);
    check(&ui, "settings_dac_filter", &mut failures);
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);
    // The switch, by finger.
    tap(&mut ui, 208.0, 249.0);
    settle(&mut ui);
    check(&ui, "settings_nos_on", &mut failures);
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);

    // Over a list, with a finger: Cancel, and a touch beside the buttons.
    for (x, y) in [(120.0, 248.0), (120.0, 40.0)] {
        ui.button(Button::Power, Press::Long);
        settle(&mut ui);
        assert!(on_the_menu(&ui));
        tap(&mut ui, x, y);
        assert!(!on_the_menu(&ui), "a touch at {x},{y}");
    }
    assert_eq!(ui.app().page().list().unwrap().title, "Settings");
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);

    // Over a song, with the keys: where they are is to be seen.
    choose(&mut ui, "Songs");
    ui.walk(Button::Play, Press::Short);
    settle(&mut ui);
    assert!(matches!(ui.app().page(), Page::NowPlaying));
    ui.button(Button::Power, Press::Long);
    settle(&mut ui);
    check(&ui, "power_menu_focus", &mut failures);
    // No swipe leads out of it, down from the top neither.
    for (from, to) in [
        ((20.0, 160.0), (200.0, 160.0)),
        ((120.0, 4.0), (120.0, 200.0)),
    ] {
        ui.touch(Touch::Down, from.0, from.1);
        for step in 1..=10 {
            let part = step as f32 / 10.0;
            let (x, y) = (
                from.0 + (to.0 - from.0) * part,
                from.1 + (to.1 - from.1) * part,
            );
            ui.touch(Touch::Move, x, y);
            ui.advance(16);
        }
        ui.touch(Touch::Up, to.0, to.1);
        settle(&mut ui);
        assert!(on_the_menu(&ui), "a swipe from {from:?}");
    }
    check(&ui, "power_menu", &mut failures);
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);
    assert!(matches!(ui.app().page(), Page::NowPlaying));

    // Over the panel, which is still there afterwards.
    ui.touch(Touch::Down, 120.0, 4.0);
    for step in 1..=10 {
        ui.touch(Touch::Move, 120.0, 4.0 + 25.0 * step as f32);
        ui.advance(16);
    }
    ui.touch(Touch::Up, 120.0, 254.0);
    settle(&mut ui);
    let panel = ui.frame().to_vec();
    ui.button(Button::Power, Press::Long);
    settle(&mut ui);
    tap(&mut ui, 120.0, 248.0);
    assert!(matches!(ui.app().page(), Page::Controls(_)));
    assert!(ui.frame() == panel, "the panel is as it was");
    // Its volume bar stops at the limit, and shows that it does.
    let volume = 24.0 + 8.0 + 128.0 + 8.0 + 28.0 + 8.0 + 14.0;
    ui.touch(Touch::Down, 60.0, volume);
    for x in [120.0, 230.0] {
        ui.touch(Touch::Move, x, volume);
        ui.advance(16);
    }
    assert_eq!(ui.app().player_state().volume, 30);
    assert!(ui.frame() == panel, "nor does it go there under the finger");
    ui.touch(Touch::Up, 230.0, volume);
    settle(&mut ui);

    // With the screen off it comes on for it.
    ui.button(Button::Power, Press::Short);
    ui.advance(16);
    ui.button(Button::Power, Press::Long);
    settle(&mut ui);
    assert!(
        ui.app().screen_on() && on_the_menu(&ui),
        "from a dark screen"
    );
    assert_eq!(ui.app().ending(), None);
    tap(&mut ui, 168.0, 116.0);
    assert_eq!(ui.app().ending(), Some(Ending::Restart));
    tap(&mut ui, 72.0, 116.0);
    assert_eq!(ui.app().ending(), Some(Ending::PowerOff));

    assert!(failures.is_empty(), "golden images differ: {failures:?}");
}
