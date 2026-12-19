//! The whole chain on screen: invented library and listener → daily job →
//! catalogue → view model → rendered frames.
//!
//! The frames are checked through the view model rather than pixel for pixel,
//! because the mixes change whenever the recommender is tuned; the pixels of
//! every screen type are covered by the golden images in `dacos-ui`. The
//! frames are also written to the test's temporary folder for a person to
//! look at: `target/tmp/real-mixes-*.png`.
//!
//! One test function, because Slint's platform can be installed once per process.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use dacos_daily::date::DAY;
use dacos_daily::{Params, build, catalog, demo};
use dacos_ui::{HEIGHT, TRANSITION_MS, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{App, Button, FakePlayer, Page, Press};

const NOON: u32 = 20_805 * DAY + 12 * 3600;

fn save(ui: &Ui, name: &str) {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("real-mixes-{name}.png"));
    let mut encoder = png::Encoder::new(
        BufWriter::new(File::create(&path).unwrap()),
        WIDTH as u32,
        HEIGHT as u32,
    );
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let data: Vec<u8> = ui
        .frame()
        .iter()
        .flat_map(|&p| rgb565_to_rgb888(p))
        .collect();
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&data)
        .unwrap();
}

fn settle(ui: &mut Ui) {
    ui.advance(TRANSITION_MS as u32 + 50);
    ui.advance(16);
    assert!(!ui.is_animating());
}

fn press(ui: &mut Ui, button: Button) {
    ui.button(button, Press::Short);
    ui.advance(16);
}

fn rows(ui: &Ui) -> Vec<(String, String)> {
    match ui.app().page() {
        Page::List(list) => list
            .rows
            .iter()
            .map(|r| (r.title.clone(), r.subtitle.clone()))
            .collect(),
        Page::NowPlaying | Page::Controls(_) => panic!("expected a list"),
    }
}

#[test]
fn the_recommenders_mixes_reach_the_screen() {
    let index = demo::library();
    let events = demo::history(&index, NOON);
    let today = build(&index, &events, None, NOON, 0, &Params::default());
    let shown = catalog(&index, Some(&today), NOON, 0);

    let mut ui = Ui::new(App::new(shown, Box::new(FakePlayer::new()))).unwrap();
    ui.set_status("9:07", 82);
    ui.advance(16);

    // Home lists today's mixes, by name, above the library.
    let home = rows(&ui);
    for (row, mix) in home.iter().zip(&today.mixes) {
        assert_eq!(row.0, mix.title);
        assert_eq!(row.1, mix.subtitle);
    }
    let rest: Vec<&str> = home[today.mixes.len()..]
        .iter()
        .map(|r| r.0.as_str())
        .collect();
    assert_eq!(rest, ["Artists", "Albums", "Songs", "Settings"]);
    save(&ui, "1-home");

    // Open the first mix with the Play button: its picks, in order.
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    let listed = rows(&ui);
    let first = &today.mixes[0];
    assert_eq!(listed.len(), first.picks.len());
    for (row, pick) in listed.iter().zip(&first.picks) {
        let track = index.track(pick.track).unwrap();
        assert_eq!(
            (row.0.as_str(), row.1.as_str()),
            (track.title.as_str(), track.artist.as_str())
        );
    }
    save(&ui, "2-mix");

    // Find a pick that is new to the listener and play it.
    let new_at = first
        .picks
        .iter()
        .position(|p| p.pool == dacos_rec::Pool::Unheard)
        .expect("the mix holds unheard music");
    for _ in 0..new_at {
        press(&mut ui, Button::Next);
    }
    save(&ui, "3-mix-scrolled");
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    let playing = ui.app().now_playing().unwrap();
    assert_eq!(playing.state.track, Some(first.picks[new_at].track));
    assert_eq!(playing.state.queue_len, first.picks.len());
    assert!(playing.reason.starts_with("New"), "{}", playing.reason);
    save(&ui, "4-now-playing-new");

    // Skip back to the first pick: a familiar one, with its own reason.
    for _ in 0..new_at {
        ui.command(dacos_ui_model::Command::PreviousTrack);
    }
    ui.advance(16);
    let playing = ui.app().now_playing().unwrap();
    assert_eq!(playing.state.track, Some(first.picks[0].track));
    assert_eq!(playing.reason, "On repeat lately");
    save(&ui, "5-now-playing-familiar");

    // Back out to Home (long press on Play), then into the library: an album
    // played from there carries no reason.
    ui.button(Button::Play, Press::Long);
    settle(&mut ui);
    ui.button(Button::Play, Press::Long);
    settle(&mut ui);
    save(&ui, "6-home-while-playing");
    let home = rows(&ui);
    let albums_at = home.iter().position(|r| r.0 == "Albums").unwrap();
    let focus = match ui.app().page() {
        Page::List(list) => list.focus,
        Page::NowPlaying | Page::Controls(_) => unreachable!(),
    };
    for _ in focus..albums_at {
        press(&mut ui, Button::Next);
    }
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    save(&ui, "7-albums");
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    let playing = ui.app().now_playing().unwrap();
    assert_eq!(playing.reason, "");
    assert_eq!(playing.state.queue_index, 0);
    save(&ui, "8-now-playing-album");

    long_lists_scroll_tap_and_remember_their_place(&mut ui);
}

/// A tap, held long enough for a scrolling list to take it as one.
fn tap(ui: &mut Ui, x: f32, y: f32) {
    ui.touch(Touch::Down, x, y);
    ui.advance(150);
    ui.touch(Touch::Up, x, y);
    settle(ui);
}

/// Songs holds every track (about 1,400 rows) while the renderer is only ever
/// given a few dozen of them. Rows deep in the list must still be the right ones.
fn long_lists_scroll_tap_and_remember_their_place(ui: &mut Ui) {
    // Back to Home, then into Songs with the buttons.
    while ui.app().depth() > 1 {
        ui.button(Button::Play, Press::Long);
        settle(ui);
    }
    let songs_at = rows(ui).iter().position(|r| r.0 == "Songs").unwrap();
    let focus = match ui.app().page() {
        Page::List(list) => list.focus,
        Page::NowPlaying | Page::Controls(_) => unreachable!(),
    };
    assert!(focus <= songs_at);
    for _ in focus..songs_at {
        press(ui, Button::Next);
    }
    ui.button(Button::Play, Press::Short);
    settle(ui);
    let songs: Vec<Option<u32>> = match ui.app().page() {
        Page::List(list) => list.rows.iter().map(|r| r.track).collect(),
        Page::NowPlaying | Page::Controls(_) => unreachable!(),
    };
    assert!(songs.len() > 1_000);

    // Walk the focus 300 rows down; the list follows it.
    const DEEP: usize = 300;
    let top = ui.frame().to_vec();
    for _ in 0..20 {
        press(ui, Button::Next);
    }
    // Once the list is scrolling, a step brings one new row near the screen
    // and the renderer is given that one row, not the whole window again.
    let before = ui.window_writes();
    for _ in 20..DEEP {
        press(ui, Button::Next);
    }
    let written = ui.window_writes() - before;
    assert_eq!(written, (DEEP - 20) as u64, "one row for each step");
    save(ui, "9-songs-deep");

    // All the way back up, the screen is exactly what it was.
    for _ in 0..DEEP {
        press(ui, Button::Previous);
    }
    settle(ui);
    assert!(
        ui.frame() == top.as_slice(),
        "the top of the list came back different"
    );
    for _ in 0..DEEP {
        press(ui, Button::Next);
    }

    // Tap the first row that is fully on screen. With the focus on the bottom
    // row, that is a few rows above it.
    let (x, y) = (120.0, 20.0 + 36.0 + 54.0 + 27.0);
    tap(ui, x, y);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    let first_tap = ui.app().now_playing().unwrap().state.queue_index;
    assert!(
        (DEEP - 4..DEEP).contains(&first_tap),
        "tapped row {first_tap}"
    );
    assert_eq!(
        ui.app().now_playing().unwrap().state.track,
        songs[first_tap]
    );

    // Back by the chevron: the list is where it was, so the same spot is the same row.
    tap(ui, 16.0, 36.0);
    assert!(matches!(ui.app().page(), Page::List(_)));
    save(ui, "10-songs-back");
    tap(ui, x, y);
    assert_eq!(ui.app().now_playing().unwrap().state.queue_index, first_tap);
    tap(ui, 16.0, 36.0);

    // Drag the list up by a few rows and let it come to rest: the same spot
    // is now a later row, and still the right track.
    ui.touch(Touch::Down, x, 250.0);
    ui.advance(16);
    for step in 1..=17 {
        ui.touch(Touch::Move, x, 250.0 - 10.0 * step as f32);
        ui.advance(16);
    }
    ui.touch(Touch::Up, x, 80.0);
    for _ in 0..120 {
        ui.advance(16);
    }
    assert!(
        matches!(ui.app().page(), Page::List(_)),
        "a drag is not a tap"
    );
    tap(ui, x, y);
    let after_drag = ui.app().now_playing().unwrap().state.queue_index;
    assert!(
        after_drag >= first_tap + 3,
        "row {after_drag} after dragging up from {first_tap}"
    );
    assert!(after_drag < songs.len());
    assert_eq!(
        ui.app().now_playing().unwrap().state.track,
        songs[after_drag]
    );
}
