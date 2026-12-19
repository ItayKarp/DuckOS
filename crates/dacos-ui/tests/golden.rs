//! Golden-image tests: the interface is rendered in software with a clock the
//! test controls, so every frame is reproducible pixel for pixel.
//!
//! Everything runs in one test function because Slint's platform can be
//! installed once per process.
//!
//! To accept new images after an intended change:
//! `DACOS_BLESS=1 cargo test -p dacos-ui --test golden`

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

use dacos_ui::{HEIGHT, TRANSITION_MS, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::bluetooth::{FAKE_CONNECT_MS, FAKE_POWER_ON_MS};
use dacos_ui_model::{
    App, Button, Command, FakeBluetooth, FakePlayer, FakeWifi, Page, Press, catalog,
};

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn rgb(ui: &Ui) -> Vec<u8> {
    ui.frame()
        .iter()
        .flat_map(|&p| rgb565_to_rgb888(p))
        .collect()
}

fn write_png(path: &Path, data: &[u8]) {
    let mut encoder = png::Encoder::new(
        BufWriter::new(File::create(path).unwrap()),
        WIDTH as u32,
        HEIGHT as u32,
    );
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(data)
        .unwrap();
}

fn read_png(path: &Path) -> Vec<u8> {
    let mut reader = png::Decoder::new(BufReader::new(File::open(path).unwrap()))
        .read_info()
        .unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut data).unwrap();
    data.truncate(info.buffer_size());
    data
}

/// Compares the current frame with `tests/golden/<name>.png`.
fn check(ui: &Ui, name: &str, failures: &mut Vec<String>) {
    let path = golden_dir().join(format!("{name}.png"));
    let actual = rgb(ui);
    if std::env::var_os("DACOS_BLESS").is_some() || !path.exists() {
        write_png(&path, &actual);
        eprintln!("wrote {}", path.display());
        return;
    }
    let expected = read_png(&path);
    if expected != actual {
        let differing = expected
            .chunks(3)
            .zip(actual.chunks(3))
            .filter(|(a, b)| a != b)
            .count();
        let actual_path = std::env::temp_dir().join(format!("dacos-golden-{name}.actual.png"));
        write_png(&actual_path, &actual);
        failures.push(format!(
            "{name}: {differing} pixels differ; actual frame at {}",
            actual_path.display()
        ));
    }
}

/// Runs a transition to its end.
fn settle(ui: &mut Ui) {
    ui.advance(TRANSITION_MS as u32 + 50);
    ui.advance(16);
    assert!(!ui.is_animating());
}

fn press(ui: &mut Ui, button: Button) {
    ui.button(button, Press::Short);
    ui.advance(16);
}

#[test]
fn screens_match_their_golden_images() {
    // The radio is off until the end of the test, where the panel is shown.
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_bluetooth(Box::new(FakeBluetooth::new()))
        .with_wifi(Box::new(FakeWifi::new()))
        .with_version("0.2.0+23");
    let mut ui = Ui::new(app).unwrap();
    ui.set_status("9:07", 82);
    ui.advance(16);
    let mut failures = Vec::new();

    // Home, with the focus on the first mix.
    check(&ui, "01_home", &mut failures);

    // Buttons only from here: Next moves the focus down.
    for _ in 0..4 {
        press(&mut ui, Button::Next);
    }
    check(&ui, "02_home_focus_artists", &mut failures);

    // Play selects: push Artists. Catch the slide a third of the way through.
    ui.button(Button::Play, Press::Short);
    ui.advance(100);
    assert!(ui.is_animating());
    check(&ui, "03_push_midway", &mut failures);
    settle(&mut ui);
    check(&ui, "04_artists", &mut failures);

    // Scroll with the buttons: the list follows the focus.
    for _ in 0..8 {
        press(&mut ui, Button::Next);
    }
    check(&ui, "05_artists_scrolled", &mut failures);

    // Into an artist, then an album.
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    check(&ui, "06_artist_albums", &mut failures);
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    check(&ui, "07_album_tracks", &mut failures);

    // Play the third track: Now Playing.
    press(&mut ui, Button::Next);
    press(&mut ui, Button::Next);
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    check(&ui, "08_now_playing", &mut failures);

    // 75 seconds later, then paused.
    ui.advance(75_000);
    ui.advance(16);
    check(&ui, "09_now_playing_75s", &mut failures);
    press(&mut ui, Button::Play);
    check(&ui, "10_now_playing_paused", &mut failures);
    press(&mut ui, Button::Play);

    // Long-press Play goes back: Now Playing drops away, midway, and the
    // album at rest with the mini player.
    ui.button(Button::Play, Press::Long);
    ui.advance(100);
    check(&ui, "11_pop_midway", &mut failures);
    settle(&mut ui);
    check(&ui, "12_album_with_mini_player", &mut failures);

    // Touch: the focus bar hides at once, and the row under the finger shows
    // its pressed state while the finger is still down (after the short delay
    // a scrolling list needs to tell a tap from a drag).
    ui.touch(Touch::Down, 120.0, 20.0 + 36.0 + 44.0 * 3.0 + 22.0);
    ui.advance(150);
    ui.advance(16);
    check(&ui, "13_row_pressed", &mut failures);
    ui.touch(Touch::Up, 120.0, 20.0 + 36.0 + 44.0 * 3.0 + 22.0);
    // Now Playing is a sheet: it comes up from the bottom over the album,
    // and the status bar fades to its colour on the way.
    ui.advance(100);
    assert!(ui.is_animating());
    check(&ui, "15_now_playing_rising", &mut failures);
    settle(&mut ui);
    assert_eq!(
        *ui.app().page(),
        Page::NowPlaying,
        "tapping a track plays it"
    );

    // A volume key: the volume bar takes the status bar's place.
    press(&mut ui, Button::VolumeUp);
    ui.advance(200);
    ui.advance(16);
    check(&ui, "16_volume_bar_now_playing", &mut failures);
    ui.advance(dacos_ui::VOLUME_BAR_MS as u32 + 200);
    ui.advance(16);

    // Back to Home by touch (the back chevron), where a Now Playing row has appeared.
    for _ in 0..4 {
        ui.touch(Touch::Down, 16.0, 36.0);
        ui.touch(Touch::Up, 16.0, 36.0);
        settle(&mut ui);
    }
    assert_eq!(ui.app().depth(), 1);
    check(&ui, "14_home_while_playing", &mut failures);
    press(&mut ui, Button::VolumeDown);
    ui.advance(200);
    ui.advance(16);
    check(&ui, "17_volume_bar_home", &mut failures);

    // Screen off: black, and navigation is ignored.
    ui.command(Command::ToggleScreen);
    ui.advance(16);
    assert!(ui.frame().iter().all(|&p| p == 0));
    ui.command(Command::ToggleScreen);
    ui.advance(16);

    // The panel, pulled down from the top edge over Home, which frosts over
    // under the finger as the panel comes down onto it.
    ui.advance(dacos_ui::VOLUME_BAR_MS as u32 + 200);
    ui.advance(16);
    ui.touch(Touch::Down, 120.0, 6.0);
    ui.advance(16);
    ui.touch(Touch::Move, 121.0, 30.0);
    ui.advance(16);
    ui.touch(Touch::Move, 122.0, 46.0);
    assert!(matches!(ui.app().page(), Page::Controls(_)));
    ui.advance(16);
    check(&ui, "33_panel_held_a_quarter_down", &mut failures);
    ui.touch(Touch::Move, 122.0, 86.0);
    ui.advance(16);
    check(&ui, "34_panel_held_half_down", &mut failures);
    ui.touch(Touch::Up, 122.0, 86.0);
    ui.advance(40);
    assert!(ui.is_animating());
    check(&ui, "18_panel_coming_down", &mut failures);
    settle(&mut ui);
    check(&ui, "19_panel_bluetooth_off", &mut failures);

    // A tap on the round mark is the switch: the radio comes on.
    ui.touch(Touch::Down, 42.0, 64.0);
    ui.advance(16);
    ui.touch(Touch::Up, 42.0, 64.0);
    ui.advance(16);
    check(&ui, "20_panel_bluetooth_turning_on", &mut failures);
    ui.advance(FAKE_POWER_ON_MS);
    ui.advance(16);

    // Held, it opens the Bluetooth page, with the devices the radio
    // remembers.
    ui.touch(Touch::Down, 42.0, 64.0);
    for _ in 0..30 {
        ui.advance(16);
    }
    ui.touch(Touch::Up, 42.0, 64.0);
    settle(&mut ui);
    assert!(matches!(ui.app().page(), Page::List(l) if l.title == "Bluetooth"));
    check(&ui, "21_bluetooth_page", &mut failures);
    // Connect to the first device, and let the search find two more, one
    // of them with a Hebrew name.
    ui.touch(Touch::Down, 120.0, 137.0);
    ui.advance(16);
    ui.touch(Touch::Up, 120.0, 137.0);
    ui.advance(16);
    check(&ui, "22_bluetooth_page_connecting", &mut failures);
    ui.advance(FAKE_CONNECT_MS + 1_400);
    ui.advance(16);
    assert_eq!(ui.app().bluetooth().devices.len(), 4);
    check(&ui, "23_bluetooth_page_connected", &mut failures);
    // With the buttons: the focus shows on the device, then goes up to
    // the switch.
    press(&mut ui, Button::Next);
    press(&mut ui, Button::Previous);
    check(&ui, "24_bluetooth_page_focus_on_the_switch", &mut failures);

    // Down to the last row, and into the devices the radio remembers.
    for _ in 0..6 {
        press(&mut ui, Button::Next);
    }
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    assert!(matches!(ui.app().page(), Page::List(l) if l.title == "Known Devices"));
    check(&ui, "25_known_devices", &mut failures);
    // One of them: what is known about it, and what can be done with it.
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    assert!(matches!(ui.app().page(), Page::List(l) if l.title == "Kitchen Speaker"));
    check(&ui, "26_device", &mut failures);

    // Back three times is the panel again. Wi-Fi goes on beside it.
    for _ in 0..3 {
        ui.button(Button::Play, Press::Long);
        settle(&mut ui);
    }
    assert!(matches!(ui.app().page(), Page::Controls(_)));
    ui.touch(Touch::Down, 42.0, 120.0);
    ui.advance(16);
    ui.touch(Touch::Up, 42.0, 120.0);
    ui.advance(2_000);
    ui.advance(16);
    check(&ui, "27_panel_connected", &mut failures);

    // Put away with its handle. The status bar keeps a Bluetooth mark.
    ui.touch(Touch::Down, 120.0, 310.0);
    ui.advance(16);
    ui.touch(Touch::Up, 120.0, 310.0);
    ui.advance(90);
    check(&ui, "35_panel_going_up", &mut failures);
    settle(&mut ui);
    assert_eq!(ui.app().depth(), 1);
    check(&ui, "28_home_bluetooth_connected", &mut failures);

    // The battery's figure sits inside its body. Full, the body is all
    // fill and holds three figures; low, the fill is red and the figure
    // white; at nothing there is no fill at all.
    ui.set_status("9:07", 100);
    ui.advance(16);
    check(&ui, "29_battery_full", &mut failures);
    ui.set_status("9:07", 12);
    ui.advance(16);
    check(&ui, "30_battery_low", &mut failures);
    ui.set_status("9:07", 0);
    ui.advance(16);
    check(&ui, "31_battery_empty", &mut failures);

    // Settings, whose first rows say how Wi-Fi and Bluetooth stand and lead
    // to the same pages as the panel's buttons, held.
    ui.set_status("9:07", 82);
    while ui
        .app()
        .page()
        .list()
        .is_some_and(|l| l.rows[l.focus].title != "Settings")
    {
        press(&mut ui, Button::Next);
    }
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    check(&ui, "32_settings", &mut failures);
    // At its end, which build this is.
    for _ in 0..9 {
        press(&mut ui, Button::Next);
    }
    settle(&mut ui);
    check(&ui, "36_settings_the_build", &mut failures);

    assert!(
        failures.is_empty(),
        "golden images differ:\n{}",
        failures.join("\n")
    );
}
