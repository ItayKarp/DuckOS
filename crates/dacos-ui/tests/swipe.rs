//! Swipes: right to go back, down to leave Now Playing, up from the mini
//! player to open it. And what must stay as it was: scrolling a list, and a
//! tap whose finger moves a little.
//!
//! One test function, because Slint's platform can be installed once per
//! process.

use dacos_ui::{TRANSITION_MS, Touch, Ui};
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

fn is_list(ui: &Ui) -> bool {
    matches!(ui.app().page(), Page::List(_))
}

#[test]
fn swipes_go_back_and_open_now_playing() {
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
    ui.touch(Touch::Move, 75.0, 152.0);
    assert_eq!(ui.app().depth(), 1, "45 pixels is");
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

    // Swipe right works there too.
    swipe(&mut ui, (40.0, 120.0), (160.0, 128.0));
    assert!(is_list(&ui));
    assert_eq!(ui.app().depth(), album_depth);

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
