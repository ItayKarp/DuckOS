//! The size of the text and the accent colour, chosen in Settings, Display,
//! and what the screens look like with each.
//!
//! One test function, because Slint's platform can be installed once per
//! process. To accept new images: `DACOS_BLESS=1 cargo test -p dacos-ui --test look`

use std::cell::RefCell;
use std::cmp::Ordering;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::rc::Rc;

use dacos_ui::{BANNER_MS, HEIGHT, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{
    Accent, App, Button, Command, Equalizer, Explained, FakeBluetooth, FakeClock, FakePlayer,
    FakeUpdates, FakeWifi, Press, TextSize, Wifi, catalog,
};

fn check(ui: &Ui, name: &str) {
    let got: Vec<u8> = ui
        .frame()
        .iter()
        .flat_map(|&p| rgb565_to_rgb888(p))
        .collect();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.png"));
    if std::env::var_os("DACOS_BLESS").is_some() {
        let file = BufWriter::new(File::create(&path).unwrap());
        let mut encoder = png::Encoder::new(file, WIDTH as u32, HEIGHT as u32);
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

/// A finger that rests on a place until something comes of it, and is lifted.
fn hold(ui: &mut Ui, x: f32, y: f32) {
    ui.touch(Touch::Down, x, y);
    for _ in 0..32 {
        ui.advance(16);
    }
    ui.touch(Touch::Up, x, y);
    settle(ui);
}

fn back(ui: &mut Ui) {
    ui.walk(Button::Play, Press::Long);
    settle(ui);
}

fn home(ui: &mut Ui) {
    while ui.app().depth() > 1 {
        back(ui);
    }
}

fn pull_down(ui: &mut Ui) {
    ui.touch(Touch::Down, 120.0, 3.0);
    for step in 1..20 {
        ui.touch(Touch::Move, 120.0, 3.0 + 14.0 * step as f32);
        ui.advance(16);
    }
    ui.touch(Touch::Up, 120.0, 280.0);
    settle(ui);
}

/// A finger that is not there any more: no focus bar.
fn no_focus(ui: &mut Ui) {
    ui.touch(Touch::Down, 120.0, 40.0);
    ui.touch(Touch::Up, 120.0, 40.0);
    settle(ui);
}

#[test]
fn the_screens_take_the_size_and_the_colour_that_are_chosen() {
    let kept = Rc::new(RefCell::new(Vec::new()));
    let (sizes, accents) = (kept.clone(), kept.clone());
    let mut wifi = FakeWifi::new();
    wifi.set_power(true);
    for _ in 0..40 {
        wifi.tick(100);
    }
    wifi.join("Corner Cafe", None);
    wifi.tick(5_000);
    let app = App::new(catalog::demo(), Box::new(FakePlayer::bit_perfect()))
        .with_version("0.3.0")
        .with_space(Box::new(|| {
            Some(dacos_ui_model::Space {
                free: 74_200_000_000,
                all: 255_800_000_000,
            })
        }))
        .with_clock(Box::new(FakeClock::new(1_800_000_420, 0)))
        .with_bluetooth(Box::new(FakeBluetooth::new()))
        .with_wifi(Box::new(wifi))
        .with_updates(Box::new(FakeUpdates::new()))
        .with_adventurousness(Default::default(), Box::new(|_| ()))
        .with_equalizer(Equalizer::default(), Box::new(|_| ()))
        .with_volume_limit(100, Box::new(|_| ()))
        .with_mono(true, Box::new(|_| ()))
        .with_text_size(
            TextSize::Normal,
            Box::new(move |s| sizes.borrow_mut().push(s.name())),
        )
        .with_accent(
            Accent::Green,
            Box::new(move |a| accents.borrow_mut().push(a.name())),
        )
        .with_song_staying(false, Box::new(|_| ()))
        .with_screen_off_after(None, Box::new(|_| ()));
    let mut ui = Ui::new(app).unwrap();
    ui.set_status("9:07", 82);
    // The message about a newer version comes and goes.
    for _ in 0..(3_000 + BANNER_MS) / 16 {
        ui.advance(16);
    }
    pull_down(&mut ui);
    ui.touch(Touch::Down, 42.0, 64.0);
    ui.touch(Touch::Up, 42.0, 64.0);
    settle(&mut ui);
    home(&mut ui);

    for size in [TextSize::Small, TextSize::Large] {
        let name = |what: &str| format!("look_{}_{what}", size.name().to_lowercase());
        for page in ["Settings", "Display", "Text Size", size.name()] {
            choose(&mut ui, page);
        }
        check(&ui, &name("text_size"));
        back(&mut ui);
        no_focus(&mut ui);
        check(&ui, &name("display"));
        back(&mut ui);
        no_focus(&mut ui);
        check(&ui, &name("settings"));
        choose(&mut ui, "Adventurousness");
        check(&ui, &name("adventurousness"));
        back(&mut ui);
        choose(&mut ui, "Sound");
        no_focus(&mut ui);
        check(&ui, &name("sound"));
        hold(&mut ui, 60.0, 80.0);
        assert_eq!(ui.app().explained(), Some(Explained::Equalizer));
        check(&ui, &name("explained"));
        back(&mut ui);
        home(&mut ui);
        no_focus(&mut ui);
        check(&ui, &name("home"));
        choose(&mut ui, "Songs");
        for _ in 0..if size == TextSize::Small { 3 } else { 5 } {
            ui.walk(Button::Next, Press::Short);
        }
        ui.walk(Button::Play, Press::Short);
        settle(&mut ui);
        ui.command(Command::PlayPause);
        for _ in 0..200 {
            ui.advance(16);
        }
        check(&ui, &name("now_playing"));
        back(&mut ui);
        no_focus(&mut ui);
        check(&ui, &name("songs"));
        home(&mut ui);
        no_focus(&mut ui);
        check(&ui, &name("home_playing"));
        choose(&mut ui, "Albums");
        ui.walk(Button::Play, Press::Short);
        settle(&mut ui);
        check(&ui, &name("album"));
        home(&mut ui);
        ui.touch(Touch::Down, 80.0, 300.0);
        ui.touch(Touch::Up, 80.0, 300.0);
        settle(&mut ui);
        ui.touch(Touch::Down, 224.0, 36.0);
        ui.touch(Touch::Up, 224.0, 36.0);
        settle(&mut ui);
        check(&ui, &name("queue"));
        home(&mut ui);
        choose(&mut ui, "Settings");
        choose(&mut ui, "Bluetooth");
        no_focus(&mut ui);
        check(&ui, &name("bluetooth"));
        back(&mut ui);
        choose(&mut ui, "About");
        check(&ui, &name("about"));
        back(&mut ui);
        choose(&mut ui, "Software Update");
        for _ in 0..200 {
            ui.advance(16);
        }
        check(&ui, &name("update"));
        choose(&mut ui, "What's New");
        check(&ui, &name("whats_new"));
        home(&mut ui);
    }
    for page in ["Settings", "Display", "Text Size", "Normal"] {
        choose(&mut ui, page);
    }
    home(&mut ui);

    for accent in Accent::ALL {
        for page in ["Settings", "Display", "Accent Color", accent.name()] {
            choose(&mut ui, page);
        }
        let name = |what: &str| format!("look_{}_{what}", accent.name().to_lowercase());
        check(&ui, &name("colors"));
        // The other screens take it from the same place: one colour is enough.
        if accent != Accent::Purple {
            home(&mut ui);
            continue;
        }
        back(&mut ui);
        back(&mut ui);
        choose(&mut ui, "Sound");
        check(&ui, &name("sound"));
        home(&mut ui);
        choose(&mut ui, "Songs");
        for _ in 0..5 {
            ui.walk(Button::Next, Press::Short);
        }
        no_focus(&mut ui);
        check(&ui, &name("songs"));
        pull_down(&mut ui);
        check(&ui, &name("panel"));
        home(&mut ui);
        for page in ["Settings", "Sound", "Equalizer", "Bass Boost", "New Preset"] {
            choose(&mut ui, page);
        }
        for _ in 0..4 {
            ui.walk(Button::Next, Press::Short);
        }
        ui.walk(Button::Play, Press::Short);
        settle(&mut ui);
        check(&ui, &name("keyboard"));
        back(&mut ui);
        home(&mut ui);
    }
    let names = Accent::ALL.iter().skip(1).map(|a| a.name());
    let wanted: Vec<&str> = ["Small", "Large", "Normal"]
        .into_iter()
        .chain(names)
        .collect();
    assert_eq!(*kept.borrow(), wanted);
}
