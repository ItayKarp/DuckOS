//! A finger held on a setting, and the panel it opens.
//!
//! One test: the toolkit allows one interface a process.

use std::cmp::Ordering;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use dacos_ui::{HEIGHT, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{App, Button, Command, Explained, FakePlayer, Page, Press, Switch, catalog};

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

/// A finger that rests on a place until something comes of it, and is lifted.
fn hold(ui: &mut Ui, x: f32, y: f32) {
    ui.touch(Touch::Down, x, y);
    for _ in 0..32 {
        ui.advance(16);
    }
    ui.touch(Touch::Up, x, y);
    settle(ui);
}

fn swipe(ui: &mut Ui, from: (f32, f32), to: (f32, f32)) {
    ui.touch(Touch::Down, from.0, from.1);
    for step in 1..=8 {
        let part = step as f32 / 8.0;
        let (x, y) = (
            from.0 + (to.0 - from.0) * part,
            from.1 + (to.1 - from.1) * part,
        );
        ui.touch(Touch::Move, x, y);
        ui.advance(16);
    }
    ui.touch(Touch::Up, to.0, to.1);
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
    // As a finger sees it: no bar.
    tap(ui, 120.0, 40.0);
}

fn back(ui: &mut Ui) {
    ui.walk(Button::Play, Press::Long);
    settle(ui);
}

/// The first row the panel covers. At its left edge, below its round corner,
/// there is nothing on it: the colour of the lowest pixel goes up to there.
fn panel_top(ui: &Ui) -> usize {
    const CORNER: usize = 18;
    let at = |y: usize| ui.frame()[y * WIDTH + CORNER];
    let panel = at(HEIGHT - 1);
    (24..HEIGHT)
        .find(|&y| (y..y + 4).all(|y| y >= HEIGHT || at(y) == panel))
        .unwrap()
}

/// The page is the same. The arrows at its sides and the status bar's signs
/// are left out: the renderer can go twice over their edges when a part of
/// the screen is drawn again.
fn same(ui: &Ui, before: &[u16]) -> bool {
    let rows = ui.frame().chunks(WIDTH).zip(before.chunks(WIDTH));
    rows.skip(24).all(|(a, b)| a[24..212] == b[24..212])
}

#[test]
fn a_finger_held_on_a_setting_opens_what_it_does() {
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_adventurousness(Default::default(), Box::new(|_| ()))
        .with_volume_limit(60, Box::new(|_| ()))
        .with_start_volume(None, Box::new(|_| ()))
        .with_dac_filter(Default::default(), Box::new(|_| ()))
        .with_nos(false, Box::new(|_| ()))
        .with_song_staying(false, Box::new(|_| ()))
        .with_screen_off_after(None, Box::new(|_| ()));
    let mut ui = Ui::new(app).unwrap();
    ui.set_status("9:07", 82);
    settle(&mut ui);
    let mut failures = Vec::new();

    choose(&mut ui, "Settings");
    choose(&mut ui, "Sound");
    let bare = ui.frame().to_vec();
    let depth = ui.app().depth();
    let nos = |ui: &Ui| ui.app().page().list().unwrap().rows[3].switch;

    // NOS, held anywhere on its row: also on its switch, which stays as it
    // is, under the finger and when that is lifted.
    let on_nos = (208.0, 256.0);
    hold(&mut ui, on_nos.0, on_nos.1);
    assert_eq!(nos(&ui), Some(Switch::Off));
    assert_eq!(ui.app().explained(), Some(Explained::Nos));
    check(&ui, "explained_nos", &mut failures);
    let top = panel_top(&ui) as f32;

    // Nothing under it is touched, and it stays under a finger on it.
    tap(&mut ui, 208.0, top + 30.0);
    swipe(&mut ui, (20.0, top + 40.0), (200.0, top + 40.0));
    swipe(&mut ui, (120.0, 100.0), (180.0, 80.0));
    assert_eq!(ui.app().explained(), Some(Explained::Nos));

    // A tap beside it, on another row, only closes it.
    tap(&mut ui, 180.0, 86.0);
    assert_eq!(ui.app().depth(), depth);
    assert_eq!(ui.app().explained(), None);
    assert_eq!(nos(&ui), Some(Switch::Off));
    assert!(same(&ui, &bare), "the page is as it was");

    // So do a finger going down and the way back.
    for way in 0..2 {
        hold(&mut ui, 60.0, on_nos.1);
        assert!(ui.app().explained().is_some());
        if way == 0 {
            swipe(&mut ui, (120.0, top + 20.0), (120.0, top + 90.0));
        } else {
            ui.button(Button::Play, Press::Long);
            settle(&mut ui);
        }
        assert_eq!((ui.app().explained(), ui.app().depth()), (None, depth));
        assert!(same(&ui, &bare), "way {way}");
    }

    // It moves: half way up the page is darker and the panel below its place.
    // The finger is still there, and moves a little: nothing comes of that.
    ui.touch(Touch::Down, on_nos.0, on_nos.1);
    for _ in 0..60 {
        ui.advance(10);
        if ui.app().explained().is_some() {
            break;
        }
    }
    ui.advance(40);
    assert!(panel_top(&ui) as f32 > top);
    ui.touch(Touch::Move, on_nos.0, on_nos.1 + 3.0);
    settle(&mut ui);
    ui.touch(Touch::Up, on_nos.0, on_nos.1 + 3.0);
    settle(&mut ui);
    assert_eq!(ui.app().explained(), Some(Explained::Nos));
    assert_eq!(panel_top(&ui) as f32, top);

    // The power menu comes over it and leaves it as it was.
    let open = ui.frame().to_vec();
    ui.button(Button::Power, Press::Long);
    settle(&mut ui);
    assert!(matches!(ui.app().page(), Page::Power(_)));
    ui.command(Command::Back);
    settle(&mut ui);
    assert!(same(&ui, &open), "still explained");
    back(&mut ui);

    // A tap still does what it did.
    tap(&mut ui, 208.0, 256.0);
    assert_eq!(nos(&ui), Some(Switch::On));
    tap(&mut ui, 208.0, 256.0);

    // Each of them is on a row somewhere, is shown whole and leaves a good
    // part of the page to be seen.
    let mut seen = Vec::new();
    for (pages, what, name) in [
        (
            &["Sound"][..],
            Explained::VolumeLimit,
            "explained_volume_limit",
        ),
        (
            &["Sound"],
            Explained::StartingVolume,
            "explained_starting_volume",
        ),
        (&["Sound"], Explained::DacFilter, "explained_dac_filter"),
        (&[], Explained::Adventurousness, "explained_adventurousness"),
        (
            &["Display"],
            Explained::AlwaysOnSong,
            "explained_always_on_song",
        ),
    ] {
        while ui.app().page().list().unwrap().title != "Settings" {
            back(&mut ui);
        }
        for page in pages {
            choose(&mut ui, page);
        }
        let list = ui.app().page().list().unwrap();
        let row = list
            .rows
            .iter()
            .position(|r| r.explained == Some(what))
            .unwrap();
        let two_line = list.rows.iter().any(|r| !r.subtitle.is_empty());
        let height = if two_line { 54.0 } else { 44.0 };
        let y = 60.0 + (row as f32 + 0.5) * height;
        hold(&mut ui, 60.0, y);
        assert_eq!(ui.app().explained(), Some(what));
        seen.push(what);
        check(&ui, name, &mut failures);
        assert!(panel_top(&ui) >= 110, "{name} is too long");
        back(&mut ui);
    }
    seen.push(Explained::Nos);
    // Shown by their own test, `balance`.
    seen.extend([Explained::Balance, Explained::Mono]);
    // And that of the equaliser in the test of that name.
    seen.push(Explained::Equalizer);
    // And in that of the crossfade.
    seen.push(Explained::Crossfade);
    seen.push(Explained::AfterAnAlbum);
    // And in that of the charge limit.
    seen.push(Explained::ChargeLimit);
    // And in that of the sleep timer.
    seen.push(Explained::SleepTimer);
    // And in that of the player turning itself off.
    seen.push(Explained::AutoPowerOff);
    // And in that of Play pressed twice.
    seen.push(Explained::DoublePress);
    // And in that of the reset.
    seen.push(Explained::ResetSettings);
    assert!(Explained::ALL.iter().all(|e| seen.contains(e)), "{seen:?}");

    assert!(failures.is_empty(), "golden images differ: {failures:?}");
}
