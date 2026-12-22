//! The queue: opened by its icon on Now Playing, scrolled to the song that
//! is on, and left by choosing a song; songs moved in it by their handles,
//! taken out, and put in from a list. One test function, because Slint's
//! platform can be installed once per process.
//!
//! To accept new images after an intended change:
//! `DACOS_BLESS=1 cargo test -p dacos-ui --test queue`

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

use dacos_ui::{
    BANNER_MS, HEIGHT, MODE_NAME_MS, TRANSITION_MS, Touch, Ui, WIDTH, rgb565_to_rgb888,
};
use dacos_ui_model::catalog::{Album, Artist, Track};
use dacos_ui_model::{App, Button, Catalog, FakePlayer, ListPage, Page, PlayMode, Press};

const SONGS: [&str; 9] = [
    "Paper Letters",
    "Empty Letters",
    "Last Engine",
    "Velvet Station",
    "Half Past Winter",
    "Northern Line",
    "Small Hours",
    "Copper Wire",
    "The Long Way Down",
];

fn catalog() -> Catalog {
    let artists = vec![Artist {
        id: 1,
        name: "Costa Verde".into(),
    }];
    let albums = vec![Album {
        id: 1,
        artist: 1,
        title: "Glass Season".into(),
        year: 2019,
        tint: [70, 130, 220],
    }];
    let tracks = SONGS
        .iter()
        .enumerate()
        .map(|(n, title)| Track {
            id: n as u32 + 1,
            album: 1,
            artist: 1,
            title: title.to_string(),
            duration_s: 222,
            number: 1001 + n as u32,
        })
        .collect();
    Catalog::new(artists, albums, tracks, Vec::new())
}

fn check(ui: &Ui, name: &str, failures: &mut Vec<String>) {
    let path: PathBuf =
        Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.png"));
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

fn settle(ui: &mut Ui) {
    ui.advance(TRANSITION_MS as u32 + 50);
    for _ in 0..300 {
        ui.advance(16);
        if !ui.is_animating() {
            return;
        }
    }
    panic!("still moving after five seconds");
}

fn tap(ui: &mut Ui, (x, y): (f32, f32)) {
    ui.touch(Touch::Down, x, y);
    ui.advance(16);
    ui.touch(Touch::Up, x, y);
    settle(ui);
}

fn press(ui: &mut Ui, button: Button, press: Press) {
    ui.button(button, press);
    settle(ui);
}

fn queue(ui: &Ui) -> &ListPage {
    match ui.app().page() {
        Page::List(list) if list.is_queue() => list,
        page => panic!("not the queue: {page:?}"),
    }
}

/// The middle of the `n`th row on screen.
fn row(n: usize) -> (f32, f32) {
    (100.0, 24.0 + 36.0 + 54.0 * n as f32 + 27.0)
}

/// The same on a page of one-line rows.
fn menu_row(n: usize) -> (f32, f32) {
    (100.0, 24.0 + 36.0 + 44.0 * n as f32 + 22.0)
}

/// A finger that rests where it is for half a second.
fn hold(ui: &mut Ui, (x, y): (f32, f32)) {
    ui.touch(Touch::Down, x, y);
    for _ in 0..32 {
        ui.advance(16);
    }
    ui.touch(Touch::Up, x, y);
    settle(ui);
}

/// The title of the list on screen.
fn title_of(ui: &Ui) -> String {
    ui.app().page().list().unwrap().title.clone()
}

const ICON: (f32, f32) = (219.0, 37.0);
const MODE: (f32, f32) = (169.0, 291.0);
const MINI: (f32, f32) = (90.0, 291.0);

#[test]
fn the_queue_by_touch_and_by_key() {
    let mut failures = Vec::new();
    let mut ui = Ui::new(App::new(catalog(), Box::new(FakePlayer::new()))).unwrap();
    ui.set_status("9:07", 82);
    ui.advance(16);
    // The album, from its sixth song, paused so that the pictures stay.
    press(&mut ui, Button::Next, Press::Short);
    press(&mut ui, Button::Play, Press::Short);
    press(&mut ui, Button::Play, Press::Short);
    for _ in 0..5 {
        press(&mut ui, Button::Next, Press::Short);
    }
    press(&mut ui, Button::Play, Press::Short);
    press(&mut ui, Button::Play, Press::Short);
    assert_eq!(ui.app().player_state().track, Some(6));

    // The song that is on is the first to be seen, the ones to come under it.
    tap(&mut ui, ICON);
    assert_eq!((queue(&ui).rows.len(), queue(&ui).focus), (9, 5));
    check(&ui, "queue", &mut failures);

    // A tap on the third goes there, and shows it.
    tap(&mut ui, row(2));
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    let state = ui.app().player_state();
    assert_eq!((state.track, state.queue_index), (Some(8), 7));
    press(&mut ui, Button::Play, Press::Short);
    assert!(!ui.app().player_state().playing);

    // The whole corner opens it, not just the icon; the other one goes back.
    tap(&mut ui, (140.0, 60.0));
    assert_eq!(queue(&ui).focus, 7);
    // Near the end there is less under it: the list stops at its last song.
    check(&ui, "queue_near_its_end", &mut failures);

    // With the buttons: up to the song before, and play.
    press(&mut ui, Button::Previous, Press::Short);
    press(&mut ui, Button::Previous, Press::Short);
    check(&ui, "queue_focus", &mut failures);
    press(&mut ui, Button::Play, Press::Short);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    assert_eq!(ui.app().player_state().track, Some(7));
    press(&mut ui, Button::Play, Press::Short);

    // Shuffled from the mini player, it is in its new order, from the top.
    tap(&mut ui, ICON);
    tap(&mut ui, MODE);
    ui.advance(MODE_NAME_MS as u32);
    settle(&mut ui);
    assert_eq!(ui.app().player_state().mode, PlayMode::Shuffle);
    assert_eq!(queue(&ui).focus, 0);
    check(&ui, "queue_shuffled", &mut failures);
    let third = queue(&ui).rows[2].track;
    tap(&mut ui, row(2));
    assert_eq!(ui.app().player_state().track, third, "as it is drawn");

    // The mini player goes back to the Now Playing it came from.
    let depth = ui.app().depth();
    tap(&mut ui, ICON);
    tap(&mut ui, MINI);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    assert_eq!(ui.app().depth(), depth);
    // And the left corner still leaves that.
    tap(&mut ui, (60.0, 40.0));
    assert!(matches!(ui.app().page(), Page::List(l) if l.title == "Glass Season"));

    // Out of shuffle, and the album from its first song.
    for _ in 0..3 {
        tap(&mut ui, MODE);
    }
    ui.touch(Touch::Down, 100.0, 100.0);
    ui.touch(Touch::Move, 100.0, 250.0);
    ui.touch(Touch::Up, 100.0, 250.0);
    settle(&mut ui);
    while ui.app().player_state().track != Some(1) {
        press(&mut ui, Button::Previous, Press::Short);
        let Page::List(album) = ui.app().page() else {
            panic!("the album is a list");
        };
        if album.focus == 0 {
            press(&mut ui, Button::Play, Press::Short);
            press(&mut ui, Button::Play, Press::Short);
        }
    }
    tap(&mut ui, ICON);
    let ids = |ui: &Ui| -> Vec<u32> { queue(ui).rows.iter().filter_map(|r| r.track).collect() };
    assert_eq!(ids(&ui), [1, 2, 3, 4, 5, 6, 7, 8, 9]);

    // The second song taken by its handle and carried under the third. The
    // finger is the song's: it neither scrolls, nor opens the song's page.
    let handle = |n: usize| (221.0, row(n).1);
    ui.touch(Touch::Down, handle(1).0, handle(1).1);
    for _ in 0..40 {
        ui.advance(16);
    }
    assert!(ui.app().carried().is_some());
    // Not up or down at first, a finger strays, and then it goes anywhere.
    ui.touch(Touch::Move, 211.0, row(1).1 + 30.0);
    ui.touch(Touch::Move, 120.0, row(2).1 - 10.0);
    ui.advance(16);
    check(&ui, "queue_carried", &mut failures);
    assert_eq!(ui.app().player_state().queue_len, 9);
    ui.touch(Touch::Up, 120.0, row(2).1 - 10.0);
    settle(&mut ui);
    assert_eq!(ids(&ui), [1, 3, 2, 4, 5, 6, 7, 8, 9]);
    check(&ui, "queue_moved", &mut failures);
    assert_eq!(ui.app().player_state().track, Some(1));

    // Held at the lower end of the list it scrolls, down to the last place.
    ui.touch(Touch::Down, handle(1).0, handle(1).1);
    ui.advance(16);
    ui.touch(Touch::Move, handle(1).0, 262.0);
    for _ in 0..200 {
        ui.advance(16);
    }
    assert_eq!(ui.app().carried(), Some(8));
    check(&ui, "queue_carried_to_its_end", &mut failures);
    ui.touch(Touch::Up, handle(1).0, 262.0);
    settle(&mut ui);
    assert_eq!(ids(&ui), [1, 2, 4, 5, 6, 7, 8, 9, 3]);

    // The screen going off lets go of it, where it was.
    ui.touch(Touch::Down, handle(2).0, handle(2).1);
    ui.touch(Touch::Move, handle(0).0, handle(0).1);
    ui.advance(16);
    assert_ne!(ids(&ui), [1, 2, 4, 5, 6, 7, 8, 9, 3]);
    press(&mut ui, Button::Power, Press::Short);
    ui.touch(Touch::Up, handle(0).0, handle(0).1);
    press(&mut ui, Button::Power, Press::Short);
    assert_eq!(ui.app().carried(), None);
    assert_eq!(ids(&ui), [1, 2, 4, 5, 6, 7, 8, 9, 3]);

    // A song held opens its page, and is taken out there. The list stays
    // where it was scrolled to.
    let title = |ui: &Ui, n: usize| queue(ui).rows[n].title.clone();
    hold(&mut ui, row(3));
    check(&ui, "queue_song_menu", &mut failures);
    let last = title_of(&ui);
    tap(&mut ui, menu_row(1));
    assert_eq!(ids(&ui).len(), 8);
    assert!((0..8).all(|n| title(&ui, n) != last));
    check(&ui, "queue_removed", &mut failures);

    // Put in again from the album: said over the list, and it plays on.
    tap(&mut ui, (20.0, 40.0));
    tap(&mut ui, (60.0, 40.0));
    let track = ui.app().player_state().track;
    hold(&mut ui, (100.0, 24.0 + 36.0 + 22.0));
    tap(&mut ui, menu_row(1));
    for _ in 0..30 {
        ui.advance(16);
    }
    check(&ui, "queue_added_message", &mut failures);
    let state = ui.app().player_state();
    assert_eq!((state.queue_len, state.track), (9, track));
    assert_eq!(state.up_next, 1);

    assert!(failures.is_empty(), "pictures differ: {failures:?}");
}

/// A finger that goes sideways along a row, a little at a time, and stays.
fn along(ui: &mut Ui, from: f32, to: f32, y: f32) {
    ui.touch(Touch::Down, from, y);
    for step in 1..=10 {
        ui.touch(Touch::Move, from + (to - from) * step as f32 / 10.0, y);
        ui.advance(16);
    }
}

#[test]
fn songs_are_put_into_up_next_and_taken_out_sideways() {
    let mut failures = Vec::new();
    let mut ui = Ui::new(App::new(catalog(), Box::new(FakePlayer::new()))).unwrap();
    ui.set_status("9:07", 82);
    ui.advance(16);
    press(&mut ui, Button::Next, Press::Short);
    press(&mut ui, Button::Play, Press::Short);
    press(&mut ui, Button::Play, Press::Short);
    press(&mut ui, Button::Play, Press::Short);
    press(&mut ui, Button::Play, Press::Short);
    let ids = |ui: &Ui| -> Vec<u32> { queue(ui).rows.iter().filter_map(|r| r.track).collect() };
    let up = |ui: &Ui| ui.app().player_state().up_next;
    let album = ui.app().depth();
    ui.touch(Touch::Down, 100.0, 100.0);
    ui.touch(Touch::Move, 100.0, 250.0);
    ui.touch(Touch::Up, 100.0, 250.0);
    settle(&mut ui);
    let on_album = |ui: &Ui| title_of(ui) == "Glass Season";
    assert!(on_album(&ui));

    // Not far enough, or back again: nothing, and it is no way back either.
    let y = menu_row(2).1;
    along(&mut ui, 90.0, 150.0, y);
    check(&ui, "sideways_not_yet", &mut failures);
    ui.touch(Touch::Up, 150.0, y);
    settle(&mut ui);
    along(&mut ui, 90.0, 200.0, y);
    check(&ui, "sideways_up_next", &mut failures);
    ui.touch(Touch::Move, 120.0, y);
    ui.touch(Touch::Up, 120.0, y);
    settle(&mut ui);
    assert!(on_album(&ui) && up(&ui) == 0);

    // Far enough: the third song, then the fourth. The row goes back.
    for n in [2, 3] {
        along(&mut ui, 90.0, 200.0, menu_row(n).1);
        ui.touch(Touch::Up, 200.0, menu_row(n).1);
        settle(&mut ui);
    }
    assert_eq!(up(&ui), 2);
    assert!(on_album(&ui));
    check(&ui, "sideways_added", &mut failures);

    // The queue in its parts, with what was put in over the rest.
    tap(&mut ui, MINI);
    tap(&mut ui, ICON);
    while ui.app().message().is_some() || ui.is_animating() {
        ui.advance(100);
    }
    ui.advance(BANNER_MS as u32);
    settle(&mut ui);
    assert_eq!(ids(&ui), [1, 3, 4, 2, 3, 4, 5, 6, 7, 8, 9]);
    check(&ui, "queue_up_next", &mut failures);
    // Rows on screen: the song that is on, a name, two songs, a name.
    let on = |n: usize| 24.0 + 36.0 + 54.0 * n as f32 + 34.0 * f32::from(u8::from(n > 0)) + 27.0;

    // To the left from its handle, where such a swipe begins.
    along(&mut ui, 225.0, 110.0, on(1));
    assert_eq!(ui.app().carried(), None);
    check(&ui, "sideways_out", &mut failures);
    ui.touch(Touch::Up, 110.0, on(1));
    settle(&mut ui);
    assert_eq!((ids(&ui)[..3].to_vec(), up(&ui)), (vec![1, 4, 2], 1));
    // The song that is on stays, and is no way back.
    along(&mut ui, 200.0, 60.0, on(0));
    ui.touch(Touch::Up, 60.0, on(0));
    along(&mut ui, 60.0, 200.0, on(0));
    ui.touch(Touch::Up, 200.0, on(0));
    settle(&mut ui);
    assert_eq!((ids(&ui)[0], ids(&ui).len()), (1, 10));

    // By its handle over the name, a song of the album comes into it.
    let first = on(2) + 34.0;
    ui.touch(Touch::Down, 221.0, first);
    ui.advance(16);
    for step in 1..=10 {
        ui.touch(Touch::Move, 221.0, first - 6.0 * step as f32);
        ui.advance(16);
    }
    check(&ui, "queue_carried_into_up_next", &mut failures);
    ui.touch(Touch::Up, 221.0, first - 60.0);
    settle(&mut ui);
    assert_eq!((ids(&ui)[..3].to_vec(), up(&ui)), (vec![1, 4, 2], 2));

    // The name does something only where it says so.
    let name = 24.0 + 36.0 + 54.0 + 17.0;
    tap(&mut ui, (60.0, name));
    assert_eq!(up(&ui), 2);
    tap(&mut ui, (215.0, name));
    assert_eq!((up(&ui), ids(&ui).len()), (0, 8));

    // A song held by a finger as the screen goes off is let go of.
    along(&mut ui, 200.0, 60.0, on(0) + 54.0);
    press(&mut ui, Button::Power, Press::Short);
    ui.touch(Touch::Up, 60.0, on(0) + 54.0);
    press(&mut ui, Button::Power, Press::Short);
    assert_eq!(ids(&ui).len(), 8);

    // From the left edge it is the way back, over any row.
    along(&mut ui, 20.0, 60.0, on(0));
    ui.touch(Touch::Up, 60.0, on(0));
    settle(&mut ui);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    tap(&mut ui, (60.0, 40.0));
    assert!(on_album(&ui) && ui.app().depth() < album);
    let depth = ui.app().depth();
    along(&mut ui, 30.0, 80.0, y);
    ui.touch(Touch::Up, 80.0, y);
    settle(&mut ui);
    assert_eq!(ui.app().depth(), depth - 1);

    assert!(failures.is_empty(), "pictures differ: {failures:?}");
}
