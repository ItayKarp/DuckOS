//! A swipe that skips, with a player that answers late.
//!
//! The simulator's player changes track the moment it is asked. The real
//! one is another thread: the interface asks, and learns of the new track a
//! few frames later. The slide must wait for that and start then, and a
//! swipe that changes nothing must not leave a slide lying in wait for the
//! next track that comes by itself.
//!
//! One test function, because Slint's platform can be installed once per
//! process.

use std::cell::Cell;
use std::rc::Rc;

use dacos_ui::{HEIGHT, SKIP_SLIDE_WAIT_MS, TRANSITION_MS, Touch, Ui, WIDTH, ease_out_cubic};
use dacos_ui_model::catalog::TrackId;
use dacos_ui_model::{
    App, Button, FakePlayer, Page, PlayedFrom, Player, PlayerState, Press, catalog,
};

/// How long the player takes to act on a skip.
const LATE_MS: u32 = 80;

/// The simulator's player, except that next and previous take effect
/// `LATE_MS` after they are asked for.
struct Late {
    player: FakePlayer,
    /// What has been asked for, with the time still to wait: true is next.
    waiting: Vec<(u32, bool)>,
    /// It does nothing with a swipe.
    deaf: Rc<Cell<bool>>,
}

impl Player for Late {
    fn state(&self) -> PlayerState {
        self.player.state()
    }
    fn play_queue(&mut self, tracks: Vec<(TrackId, u32)>, start: usize, from: PlayedFrom) {
        self.player.play_queue(tracks, start, from);
    }
    fn play_at(&mut self, index: usize) {
        self.player.play_at(index);
    }
    fn edit_queue(&mut self, edit: dacos_ui_model::Edit) {
        self.player.edit_queue(edit);
    }
    fn toggle(&mut self) {
        self.player.toggle();
    }
    fn next(&mut self) {
        self.waiting.push((LATE_MS, true));
    }
    fn previous(&mut self) {
        self.waiting.push((LATE_MS, false));
    }
    fn step(&mut self, next: bool) {
        if !self.deaf.get() {
            self.waiting.push((LATE_MS, next));
        }
    }
    fn seek_to(&mut self, position_ms: u32) {
        self.player.seek_to(position_ms);
    }
    fn volume_by(&mut self, steps: i8) {
        self.player.volume_by(steps);
    }

    fn set_volume(&mut self, level: u8) {
        self.player.set_volume(level);
    }

    fn limit_volume(&mut self, most: u8) {
        self.player.limit_volume(most);
    }
    fn set_balance(&mut self, balance: dacos_ui_model::Balance) {
        self.player.set_balance(balance);
    }
    fn set_equalizer(&mut self, curve: Option<dacos_ui_model::Curve>) {
        self.player.set_equalizer(curve);
    }
    fn set_mono(&mut self, on: bool) {
        self.player.set_mono(on);
    }
    fn set_crossfade(&mut self, seconds: u8) {
        self.player.set_crossfade(seconds);
    }
    fn tick(&mut self, elapsed_ms: u32) {
        self.player.tick(elapsed_ms);
        for (left, _) in &mut self.waiting {
            *left = left.saturating_sub(elapsed_ms);
        }
        let player = &mut self.player;
        self.waiting.retain(|&(left, next)| {
            if left > 0 {
                return true;
            }
            if next {
                player.next();
            } else {
                player.previous();
            }
            false
        });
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

/// A finger down at `from` and across to `to`, far enough to be a swipe. It
/// is not lifted, and no time passes after the swipe is recognised.
fn swipe_and_hold(ui: &mut Ui, from: (f32, f32), to: (f32, f32)) {
    ui.touch(Touch::Down, from.0, from.1);
    ui.advance(16);
    ui.touch(Touch::Move, to.0, to.1);
}

fn lift(ui: &mut Ui) {
    ui.touch(Touch::Up, 120.0, 120.0);
}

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

/// The art, which is the same picture whatever the time in the track.
fn art(frame: &[u16]) -> &[u16] {
    &frame[60 * WIDTH..180 * WIDTH]
}

#[test]
fn the_slide_waits_for_a_player_that_answers_late() {
    let deaf = Rc::new(Cell::new(false));
    let player = Late {
        player: FakePlayer::new(),
        waiting: Vec::new(),
        deaf: deaf.clone(),
    };
    let mut ui = Ui::new(App::new(catalog::demo(), Box::new(player))).unwrap();
    ui.advance(16);

    // Into Songs, and play the third one.
    let Page::List(home) = ui.app().page() else {
        panic!("Home is a list");
    };
    let songs = home
        .rows
        .iter()
        .position(|row| row.title == "Songs")
        .unwrap();
    for _ in 0..songs {
        ui.walk(Button::Next, Press::Short);
        ui.advance(16);
    }
    ui.walk(Button::Play, Press::Short);
    settle(&mut ui);
    for _ in 0..2 {
        ui.walk(Button::Next, Press::Short);
        ui.advance(16);
    }
    ui.walk(Button::Play, Press::Short);
    settle(&mut ui);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    let third = ui.app().player_state();
    assert_eq!(third.queue_index, 2);
    assert!(third.queue_len > 4, "Songs is a long queue");

    // Swipe left. The player has not changed track yet, and nothing moves.
    let old = ui.frame().to_vec();
    swipe_and_hold(&mut ui, (200.0, 120.0), (150.0, 122.0));
    assert_eq!(ui.app().player_state().track, third.track, "not yet");
    ui.advance(16);
    assert_eq!(
        art(ui.frame()),
        art(&old),
        "nothing slides before the track changes"
    );
    ui.advance(48);
    assert_eq!(
        ui.app().player_state().track,
        third.track,
        "64 ms: still not"
    );
    let old = ui.frame().to_vec();
    // 80 ms after it was asked the player changes track, and the slide
    // starts there, from what was showing.
    ui.advance(16);
    assert_eq!(ui.app().player_state().queue_index, 3, "the next track");
    assert_eq!(ui.frame(), &old[..], "the slide starts from the old screen");
    ui.advance(16);
    assert!(
        has_moved(ui.frame(), &old, carried(16), true),
        "off to the left"
    );
    lift(&mut ui);
    settle(&mut ui);
    assert_ne!(ui.frame(), &old[..], "the new track's screen");

    // Swipe right, early in the track: the same the other way.
    swipe_and_hold(&mut ui, (40.0, 120.0), (90.0, 122.0));
    ui.advance(64);
    let old = ui.frame().to_vec();
    ui.advance(16);
    assert_eq!(ui.app().player_state().queue_index, 2, "the one before");
    ui.advance(16);
    assert!(
        has_moved(ui.frame(), &old, carried(16), false),
        "off to the right"
    );
    lift(&mut ui);
    settle(&mut ui);

    // A swipe that changes no track after all slides nothing. Nor does that
    // swipe lie in wait: when the next key
    // is tapped a moment later the track changes in place, as a key's does.
    deaf.set(true);
    swipe_and_hold(&mut ui, (40.0, 120.0), (90.0, 122.0));
    lift(&mut ui);
    ui.advance(96);
    assert_eq!(ui.app().player_state().queue_index, 2);
    ui.walk(Button::Next, Press::Short);
    let old = ui.frame().to_vec();
    ui.advance(96);
    assert_eq!(ui.app().player_state().queue_index, 3, "the key's track");
    // (A slide would begin on the old screen, exactly.)
    assert_ne!(ui.frame(), &old[..], "the new title, at once");
    assert_eq!(
        art(ui.frame()),
        art(&old),
        "and in place: same album, same art"
    );
    ui.advance(16);
    assert!(!has_moved(ui.frame(), &old, carried(16), true));
    settle(&mut ui);

    // And a swipe whose track comes too late to be its own does not slide:
    // here nothing comes of the swipe, and the track ends once the wait is
    // over.
    swipe_and_hold(&mut ui, (40.0, 120.0), (90.0, 122.0));
    lift(&mut ui);
    ui.advance(SKIP_SLIDE_WAIT_MS as u32 + 16);
    assert_eq!(ui.app().player_state().queue_index, 3);
    deaf.set(false);
    let length = ui.app().player_state().duration_ms;
    let at = ui.app().player_state().position_ms;
    // Play to the end of the track: the next one comes by itself.
    ui.advance(length - at - 8);
    let old = ui.frame().to_vec();
    ui.advance(16);
    assert_eq!(ui.app().player_state().queue_index, 4, "the track ended");
    assert_ne!(ui.frame(), &old[..], "the next one's screen, at once");
    ui.advance(16);
    assert!(
        !has_moved(ui.frame(), &old, carried(16), true),
        "and in place"
    );
    settle(&mut ui);

    // From a list, by the mini player: it waits for the player as well, and
    // then it alone slides.
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);
    assert!(matches!(ui.app().page(), Page::List(_)));
    swipe_and_hold(&mut ui, (200.0, 291.0), (150.0, 291.0));
    ui.advance(64);
    assert_eq!(ui.app().player_state().queue_index, 4, "not yet");
    assert_eq!(ui.doing(), "on a list");
    let old = ui.frame().to_vec();
    ui.advance(16);
    assert_eq!(ui.app().player_state().queue_index, 5);
    ui.advance(16);
    let bar = (HEIGHT - 54) * WIDTH;
    let (now, old) = (&ui.frame()[bar..], &old[bar..]);
    let by = carried(16);
    let rows = now.as_chunks::<WIDTH>().0.iter();
    for (now, old) in rows.zip(old.as_chunks::<WIDTH>().0) {
        assert_eq!(now[..WIDTH - by], old[by..], "off to the left");
    }
    lift(&mut ui);
    settle(&mut ui);
}
