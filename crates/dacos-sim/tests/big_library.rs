//! How the interface copes with a library the size of a real collection.
//! Run with `cargo test --release -p dacos-sim --test big_library -- --ignored --nocapture`.

use std::time::Instant;

use dacos_daily::date::DAY;
use dacos_daily::{Params, build, catalog};
use dacos_library::{LibIndex, LibTrack};
use dacos_ui::{TRANSITION_MS, Ui};
use dacos_ui_model::{App, Button, FakePlayer, Page, Press};

const TRACKS: u32 = 20_000;

fn big_index() -> LibIndex {
    LibIndex::new(
        (0..TRACKS)
            .map(|i| LibTrack {
                id: i + 1,
                artist: format!("Artist {:04}", i / 40),
                album: format!("Album {:05}", i / 10),
                title: format!("Song {:05}", (i * 7919) % TRACKS),
                disc: 1,
                track: (i % 10 + 1) as u16,
                duration_s: 200,
                year: 1960 + (i / 400) as u16,
                genres: vec![format!("Genre {}", i / 2500)],
                ..LibTrack::default()
            })
            .collect(),
    )
}

#[test]
#[ignore = "a timing run, not a check"]
fn a_twenty_thousand_track_library() {
    let now = 20_805 * DAY + 12 * 3600;
    let index = big_index();

    let t = Instant::now();
    let today = build(&index, &[], None, now, 0, &Params::default());
    println!(
        "daily job        {:>8.1} ms  ({} mixes)",
        t.elapsed().as_secs_f64() * 1e3,
        today.mixes.len()
    );

    let t = Instant::now();
    let shown = catalog(&index, Some(&today), now, 0);
    println!(
        "catalogue        {:>8.1} ms",
        t.elapsed().as_secs_f64() * 1e3
    );

    let t = Instant::now();
    let mut ui = Ui::new(App::new(shown, Box::new(FakePlayer::new()))).unwrap();
    ui.advance(16);
    println!(
        "first frame      {:>8.1} ms",
        t.elapsed().as_secs_f64() * 1e3
    );

    // Home → Songs: every track in one list.
    let songs_at = match ui.app().page() {
        Page::List(list) => list.rows.iter().position(|r| r.title == "Songs").unwrap(),
        Page::NowPlaying | Page::Controls(_) => unreachable!(),
    };
    for _ in 0..songs_at {
        ui.button(Button::Next, Press::Short);
    }
    ui.advance(16);
    let t = Instant::now();
    ui.button(Button::Play, Press::Short);
    println!(
        "open Songs       {:>8.1} ms",
        t.elapsed().as_secs_f64() * 1e3
    );
    let t = Instant::now();
    ui.advance(16);
    println!(
        "its first frame  {:>8.1} ms",
        t.elapsed().as_secs_f64() * 1e3
    );
    ui.advance(TRANSITION_MS as u32 + 50);
    ui.advance(16);

    let t = Instant::now();
    let steps = 200;
    for _ in 0..steps {
        ui.button(Button::Next, Press::Short);
        ui.advance(16);
    }
    println!(
        "move focus down  {:>8.2} ms per step (a frame is 16.7 ms)",
        t.elapsed().as_secs_f64() * 1e3 / f64::from(steps)
    );
    match ui.app().page() {
        Page::List(list) => assert_eq!(list.rows.len(), TRACKS as usize),
        Page::NowPlaying | Page::Controls(_) => unreachable!(),
    }
}
