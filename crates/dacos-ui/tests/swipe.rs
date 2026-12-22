//! Swipes: right to go back, down to leave Now Playing, up from the mini
//! player to open it, and on Now Playing left and right for the next track
//! and the one before, the screen sliding the way the finger went. And what
//! must stay as it was: scrolling a list, and a tap whose finger moves a
//! little.
//!
//! One test function, because Slint's platform can be installed once per
//! process.

use dacos_ui::{TRANSITION_MS, Touch, Ui, WIDTH, ease_out_cubic};
use dacos_ui_model::{App, Button, FakePlayer, Page, Press, catalog};

/// Lets a slide, or a list that was flicked, come to rest.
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

fn press(ui: &mut Ui, button: Button) {
    ui.button(button, Press::Short);
    ui.advance(16);
}

/// A finger down at `from`, across to `to` in eight steps a frame apart, and
/// up again.
fn swipe(ui: &mut Ui, from: (f32, f32), to: (f32, f32)) {
    ui.touch(Touch::Down, from.0, from.1);
    ui.advance(16);
    for step in 1..=8 {
        let t = step as f32 / 8.0;
        ui.touch(
            Touch::Move,
            from.0 + (to.0 - from.0) * t,
            from.1 + (to.1 - from.1) * t,
        );
        ui.advance(16);
    }
    ui.touch(Touch::Up, to.0, to.1);
    settle(ui);
}

/// How far across a transition has carried the screen `ms` after it began.
fn carried(ms: u32) -> usize {
    (ease_out_cubic(ms as f32 / TRANSITION_MS as f32) * WIDTH as f32 + 0.5) as usize
}

/// Under the status bar and the back mark, every row of `frame` is `old`
/// moved `by` pixels: to the left, or to the right.
fn has_moved(frame: &[u16], old: &[u16], by: usize, left: bool) -> bool {
    let (frame, old) = (frame.as_chunks::<WIDTH>().0, old.as_chunks::<WIDTH>().0);
    frame.iter().zip(old).skip(50).all(|(frame, old)| {
        if left {
            frame[..WIDTH - by] == old[by..]
        } else {
            frame[by..] == old[..WIDTH - by]
        }
    })
}

fn is_list(ui: &Ui) -> bool {
    matches!(ui.app().page(), Page::List(_))
}

#[test]
fn swipes_go_back_open_now_playing_and_skip_tracks() {
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()));
    let mut ui = Ui::new(app).unwrap();
    ui.advance(16);

    // On Home there is nowhere to go back to. A swipe right across a row
    // does nothing: above all it does not open the row it crossed.
    swipe(&mut ui, (30.0, 120.0), (150.0, 124.0));
    assert_eq!(ui.app().depth(), 1, "a swipe is not a tap");
    // Nor does a swipe left.
    swipe(&mut ui, (200.0, 120.0), (60.0, 118.0));
    assert_eq!(ui.app().depth(), 1);

    // Too far for a tap and too short for a swipe, whichever way it went:
    // the row under it is not opened either.
    for to in [(48.0, 121.0), (12.0, 120.0), (42.0, 130.0), (32.0, 135.0)] {
        swipe(&mut ui, (30.0, 120.0), to);
        assert_eq!(ui.app().depth(), 1, "to {to:?}");
    }

    // The screen goes off under a finger, which lifts while it is dark. When
    // it is on again nothing is left of that touch: a finger that moves
    // without having come down does nothing, and the panel stays away.
    ui.touch(Touch::Down, 120.0, 5.0);
    ui.advance(16);
    ui.button(Button::Power, Press::Short);
    ui.touch(Touch::Up, 120.0, 5.0);
    ui.advance(16);
    ui.button(Button::Power, Press::Short);
    ui.touch(Touch::Move, 120.0, 200.0);
    settle(&mut ui);
    assert!(is_list(&ui), "no panel");
    assert_eq!(ui.app().depth(), 1);

    // Into Artists with the buttons, as the golden test does. The touches
    // hid the focus bar, and the first press only brings it back.
    press(&mut ui, Button::Next);
    for _ in 0..4 {
        press(&mut ui, Button::Next);
    }
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    assert_eq!(ui.app().depth(), 2);

    // Swipe right: back. It happens under the finger, once it has gone far
    // enough, not when it lifts.
    ui.touch(Touch::Down, 30.0, 150.0);
    ui.advance(16);
    ui.touch(Touch::Move, 50.0, 151.0);
    ui.advance(16);
    assert_eq!(ui.app().depth(), 2, "20 pixels is not yet a swipe");
    ui.touch(Touch::Move, 60.0, 152.0);
    assert_eq!(ui.app().depth(), 1, "30 pixels is");
    ui.advance(16);
    assert!(ui.is_animating(), "the screen slides back");
    // The finger carries on and lifts; nothing more comes of it.
    ui.touch(Touch::Move, 160.0, 150.0);
    ui.touch(Touch::Up, 160.0, 150.0);
    settle(&mut ui);
    assert_eq!(ui.app().depth(), 1);
    assert!(is_list(&ui));

    // Down to an album and play its third track.
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    for _ in 0..8 {
        press(&mut ui, Button::Next);
    }
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    press(&mut ui, Button::Next);
    press(&mut ui, Button::Next);
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    let album_depth = ui.app().depth() - 1;
    assert_eq!(album_depth, 4, "Home, Artists, an artist, an album");
    let track = ui.app().player_state().track;
    assert!(track.is_some());

    // Swipe down on Now Playing: back to the album, still playing.
    swipe(&mut ui, (120.0, 90.0), (126.0, 200.0));
    assert!(is_list(&ui), "down closes Now Playing");
    assert_eq!(ui.app().depth(), album_depth);
    assert_eq!(ui.app().player_state().track, track);

    // The mini player is at the bottom now. Swipe up from it: Now Playing.
    swipe(&mut ui, (120.0, 304.0), (116.0, 230.0));
    assert_eq!(
        *ui.app().page(),
        Page::NowPlaying,
        "up from the mini player"
    );

    // On Now Playing sideways is through the queue. Swipe left: the next
    // track, under the finger, and the screen stays.
    let playing_depth = ui.app().depth();
    ui.touch(Touch::Down, 200.0, 120.0);
    ui.advance(16);
    ui.touch(Touch::Move, 180.0, 121.0);
    ui.advance(16);
    assert_eq!(
        ui.app().player_state().track,
        track,
        "20 pixels is not yet a swipe"
    );
    let old = ui.frame().to_vec();
    ui.touch(Touch::Move, 155.0, 122.0);
    let next = ui.app().player_state().track;
    assert!(next.is_some());
    assert_ne!(next, track, "45 pixels to the left is the next track");
    // The screen goes the way the finger went: the old track's off to the
    // left, the new one's following it in from the right.
    ui.advance(16);
    assert!(ui.is_animating());
    let by = carried(16);
    assert!(
        (20..60).contains(&by),
        "a frame in, it has gone {by} pixels"
    );
    assert!(has_moved(ui.frame(), &old, by, true), "to the left");
    ui.advance(64);
    let by = carried(80);
    assert!(by > WIDTH / 2, "80 ms in, it is over half way: {by}");
    assert!(has_moved(ui.frame(), &old, by, true));
    // The finger carries on and lifts: one swipe is one track.
    ui.touch(Touch::Move, 60.0, 124.0);
    ui.touch(Touch::Up, 60.0, 124.0);
    settle(&mut ui);
    assert_ne!(ui.frame(), &old[..], "the new track's screen");
    assert_eq!(ui.app().player_state().track, next);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    assert_eq!(ui.app().depth(), playing_depth);
    assert!(ui.app().player_state().playing, "and it goes on playing");

    // Swipe right, while the track has only just begun: the one before,
    // and the screen goes off to the right.
    assert!(ui.app().player_state().position_ms < 3_000);
    ui.touch(Touch::Down, 40.0, 120.0);
    ui.advance(16);
    let old = ui.frame().to_vec();
    ui.touch(Touch::Move, 85.0, 122.0);
    assert_eq!(ui.app().player_state().track, track, "right is previous");
    ui.advance(16);
    assert!(
        has_moved(ui.frame(), &old, carried(16), false),
        "to the right"
    );
    ui.touch(Touch::Up, 85.0, 122.0);
    settle(&mut ui);
    assert_eq!(ui.app().player_state().track, track);
    assert_eq!(
        *ui.app().page(),
        Page::NowPlaying,
        "and no longer the way back"
    );
    assert_eq!(ui.app().depth(), playing_depth);

    // Further into a track a swipe right is still to the one before, where
    // the previous key would start it again.
    swipe(&mut ui, (200.0, 120.0), (100.0, 120.0));
    ui.advance(5_000);
    assert!(ui.app().player_state().position_ms > 3_000);
    ui.touch(Touch::Down, 40.0, 120.0);
    ui.advance(16);
    let old = ui.frame().to_vec();
    ui.touch(Touch::Move, 85.0, 122.0);
    assert_eq!(ui.app().player_state().track, track);
    ui.advance(16);
    assert!(has_moved(ui.frame(), &old, carried(16), false));
    ui.touch(Touch::Up, 85.0, 122.0);
    settle(&mut ui);

    // Before the first of the queue there is none: the screen gives a little
    // and comes back, and the track plays on.
    swipe(&mut ui, (40.0, 120.0), (100.0, 120.0));
    swipe(&mut ui, (40.0, 120.0), (100.0, 120.0));
    assert_eq!(ui.app().player_state().queue_index, 0);
    ui.advance(5_000);
    let first = ui.app().player_state();
    ui.touch(Touch::Down, 40.0, 120.0);
    ui.advance(16);
    let old = ui.frame().to_vec();
    ui.touch(Touch::Move, 85.0, 122.0);
    ui.advance(16);
    ui.advance(48);
    assert_eq!(ui.doing(), "nowhere to slide to");
    let art = 60 * WIDTH..180 * WIDTH;
    assert_ne!(ui.frame()[art.clone()], old[art.clone()], "it gives");
    ui.touch(Touch::Up, 85.0, 122.0);
    settle(&mut ui);
    assert_eq!(ui.frame()[art.clone()], old[art], "and is back");
    let now = ui.app().player_state();
    assert_eq!(now.track, first.track);
    assert!(now.playing && now.position_ms > first.position_ms);
    swipe(&mut ui, (200.0, 120.0), (100.0, 120.0));
    swipe(&mut ui, (200.0, 120.0), (100.0, 120.0));
    assert_eq!(ui.app().player_state().track, track);

    // A swipe across the keys under the art is a swipe, not a press of the
    // key it began on: from the pause key to the left is the next track,
    // still playing.
    swipe(&mut ui, (120.0, 293.0), (30.0, 290.0));
    assert_eq!(ui.app().player_state().track, next);
    assert!(
        ui.app().player_state().playing,
        "the pause key was not pressed"
    );
    swipe(&mut ui, (40.0, 120.0), (160.0, 128.0));
    assert_eq!(ui.app().player_state().track, track);

    // Down is still the way out.
    swipe(&mut ui, (120.0, 90.0), (126.0, 200.0));
    assert!(is_list(&ui));
    assert_eq!(ui.app().depth(), album_depth);

    // And on a list a swipe left is still nothing, playing or not.
    swipe(&mut ui, (200.0, 150.0), (60.0, 148.0));
    assert!(is_list(&ui));
    assert_eq!(ui.app().depth(), album_depth);
    assert_eq!(ui.app().player_state().track, track);

    // Swipe up that does not begin on the mini player is not a swipe of
    // ours: the list keeps the touch, and nothing is opened.
    swipe(&mut ui, (120.0, 200.0), (118.0, 100.0));
    assert!(is_list(&ui));
    assert_eq!(ui.app().depth(), album_depth);

    // Back out to Artists with two swipes.
    swipe(&mut ui, (30.0, 150.0), (150.0, 150.0));
    swipe(&mut ui, (30.0, 150.0), (150.0, 150.0));
    assert_eq!(ui.app().depth(), 2);

    // Scrolling is untouched: a finger going up the list moves it and
    // goes nowhere.
    let before = ui.frame().to_vec();
    swipe(&mut ui, (120.0, 240.0), (122.0, 110.0));
    assert_eq!(ui.app().depth(), 2);
    assert_ne!(ui.frame(), &before[..], "the list scrolled");

    // A tap whose finger shifts a few pixels is still a tap.
    ui.touch(Touch::Down, 120.0, 150.0);
    ui.advance(150);
    ui.touch(Touch::Move, 125.0, 152.0);
    ui.advance(16);
    ui.touch(Touch::Up, 125.0, 152.0);
    settle(&mut ui);
    assert_eq!(ui.app().depth(), 3, "the row under the finger opened");
}
