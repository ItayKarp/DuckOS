//! Buttons first, touch as an accelerator.
//!
//! The device has six keys. Every screen must be fully usable with them, so
//! all input is reduced to a small vocabulary of [`Command`]s and the mapping
//! from key to command depends only on what kind of screen is showing.
//! This is the default mapping of docs/software-architecture.md §11; it is a
//! starting proposal to test with real thumbs.

/// The six physical keys of the Variations V1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Button {
    VolumeUp,
    VolumeDown,
    Power,
    Previous,
    Play,
    Next,
}

/// How a key was pressed. Detected in software; there is no co-processor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Press {
    Short,
    Long,
    /// Auto-repeat while held.
    Repeat,
    /// The end of a long press, of a key that goes on doing something while
    /// it is held.
    Release,
}

/// What kind of screen is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Context {
    List,
    NowPlaying,
    ScreenOff,
}

/// Everything the interface can be asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Command {
    Up,
    Down,
    Select,
    Back,
    PlayPause,
    NextTrack,
    PreviousTrack,
    /// Move the place that is being chosen in the song by this many seconds.
    Seek(i8),
    /// Go to that place.
    SeekDone,
    VolumeUp,
    VolumeDown,
    /// In order, shuffle, loop, loop one, and round again. No key has it.
    NextMode,
    /// Turn the screen off and lock touch, or back on. Buttons stay live.
    ToggleScreen,
    /// Asks whether to power off or restart. Also with the screen off.
    PowerMenu,
    /// Likes the song that is on, or takes the like back. No key has it.
    Like,
    /// Opens what can be said about the song that is on: like it, hide it,
    /// hide its artist, or keep it out of its mix. No key has it.
    SongMenu,
}

/// The default key mapping.
pub fn map(button: Button, press: Press, context: Context) -> Option<Command> {
    use Button::*;
    use Command as C;
    Some(match (button, press, context) {
        // Volume keys always mean volume.
        (VolumeUp, _, _) => C::VolumeUp,
        (VolumeDown, _, _) => C::VolumeDown,

        (Power, Press::Short, _) => C::ToggleScreen,
        (Power, Press::Long, _) => C::PowerMenu,
        (Power, Press::Repeat | Press::Release, _) => return None,

        // Whatever is on screen by then.
        (Previous | Next, Press::Release, _) => C::SeekDone,

        // Lists: Previous / Next move the focus, Play selects, long Play goes back.
        (Previous, Press::Short | Press::Repeat, Context::List) => C::Up,
        (Next, Press::Short | Press::Repeat, Context::List) => C::Down,
        (Play, Press::Short, Context::List) => C::Select,
        (Play, Press::Long, Context::List) => C::Back,
        (Previous | Next, Press::Long, Context::List) => return None,

        // Now Playing and screen off: the same three keys are transport.
        (Previous, Press::Short, _) => C::PreviousTrack,
        (Next, Press::Short, _) => C::NextTrack,
        (Previous, Press::Long | Press::Repeat, _) => C::Seek(-10),
        (Next, Press::Long | Press::Repeat, _) => C::Seek(10),
        (Play, Press::Short, _) => C::PlayPause,
        (Play, Press::Long, Context::NowPlaying) => C::Back,
        (Play, _, _) => return None,
    })
}

/// Hold a key this long for a long press.
pub const LONG_PRESS_MS: u64 = 450;
/// A key that acts on the way down starts repeating after this long …
pub const REPEAT_DELAY_MS: u64 = 400;
/// … at this interval.
pub const REPEAT_EVERY_MS: u64 = 110;
/// A held volume key speeds up: (held this long, a step this often). A tap
/// is one step and nothing more happens until [`REPEAT_DELAY_MS`]; then a
/// few steps slow enough to count, and from about a second and a half on
/// the scale runs: end to end in under four seconds.
pub const VOLUME_REPEAT: [(u64, u64); 3] = [(0, 120), (900, 60), (1_600, 25)];
/// The most steps one look at the keys may make up for. A screen that takes
/// 20 ms to draw must not slow the volume down, and one that hangs must not
/// make it jump.
const VOLUME_CATCH_UP: usize = 4;

/// How often a key held for `held_for_ms` repeats.
fn repeat_every(button: Button, held_for_ms: u64) -> u64 {
    if !matches!(button, Button::VolumeUp | Button::VolumeDown) {
        return REPEAT_EVERY_MS;
    }
    VOLUME_REPEAT
        .iter()
        .rev()
        .find(|&&(from, _)| held_for_ms >= from)
        .map_or(REPEAT_EVERY_MS, |&(_, every)| every)
}

/// Interval of repeats after a long press (seeking).
pub const LONG_REPEAT_EVERY_MS: u64 = 300;

const BUTTONS: [Button; 6] = [
    Button::VolumeUp,
    Button::VolumeDown,
    Button::Power,
    Button::Previous,
    Button::Play,
    Button::Next,
];

#[derive(Debug, Clone, Copy)]
struct Held {
    since_ms: u64,
    last_fire_ms: u64,
    /// Already acted when the key went down; holding it repeats.
    fired_on_down: bool,
    long_fired: bool,
}

/// Turns raw key-down and key-up edges into [`Press`]es.
///
/// Keys that move something (volume everywhere, Previous and Next in lists)
/// act the moment they go down and repeat while held, so the interface never
/// waits for a release. Keys that have a long press (Play, Power, and the
/// transport keys outside lists) act on release, or at the long-press
/// threshold, whichever comes first.
///
/// The caller supplies the time, so the same code runs on the device and in
/// tests.
#[derive(Debug, Clone, Default)]
pub struct PressDetector {
    held: [Option<Held>; 6],
}

fn acts_on_down(button: Button, context: Context) -> bool {
    matches!(button, Button::VolumeUp | Button::VolumeDown)
        || (context == Context::List && matches!(button, Button::Previous | Button::Next))
}

impl PressDetector {
    pub fn new() -> PressDetector {
        PressDetector::default()
    }

    fn slot(button: Button) -> usize {
        BUTTONS
            .iter()
            .position(|&b| b == button)
            .expect("all buttons are listed")
    }

    /// A key went down. Returns the press to act on now, if any.
    pub fn down(&mut self, button: Button, now_ms: u64, context: Context) -> Option<Press> {
        let slot = Self::slot(button);
        if self.held[slot].is_some() {
            return None; // already down: ignore a duplicate edge
        }
        let fired_on_down = acts_on_down(button, context);
        self.held[slot] = Some(Held {
            since_ms: now_ms,
            last_fire_ms: now_ms,
            fired_on_down,
            long_fired: false,
        });
        fired_on_down.then_some(Press::Short)
    }

    /// A key came up. Returns the press to act on now, if any.
    pub fn up(&mut self, button: Button) -> Option<Press> {
        let held = self.held[Self::slot(button)].take()?;
        if held.long_fired {
            return matches!(button, Button::Previous | Button::Next).then_some(Press::Release);
        }
        (!held.fired_on_down).then_some(Press::Short)
    }

    /// Call regularly while any key is held. Returns long presses and repeats
    /// that have come due.
    pub fn poll(&mut self, now_ms: u64) -> Vec<(Button, Press)> {
        let mut due = Vec::new();
        for (slot, held) in self.held.iter_mut().enumerate() {
            let Some(h) = held else { continue };
            let button = BUTTONS[slot];
            let held_for = now_ms.saturating_sub(h.since_ms);
            let since_fire = now_ms.saturating_sub(h.last_fire_ms);
            if matches!(button, Button::VolumeUp | Button::VolumeDown) {
                // Each step is due a set time after the one before it was
                // due, not after it was noticed: the keys are looked at once
                // a frame, which is slower than the fastest steps.
                let mut steps = 0;
                loop {
                    let every = repeat_every(button, h.last_fire_ms - h.since_ms);
                    let next = (h.last_fire_ms + every).max(h.since_ms + REPEAT_DELAY_MS);
                    if now_ms < next {
                        break;
                    }
                    if steps == VOLUME_CATCH_UP {
                        h.last_fire_ms = now_ms;
                        break;
                    }
                    h.last_fire_ms = next;
                    steps += 1;
                    due.push((button, Press::Repeat));
                }
            } else if h.fired_on_down {
                if held_for >= REPEAT_DELAY_MS && since_fire >= repeat_every(button, held_for) {
                    h.last_fire_ms = now_ms;
                    due.push((button, Press::Repeat));
                }
            } else if !h.long_fired {
                if held_for >= LONG_PRESS_MS {
                    h.long_fired = true;
                    h.last_fire_ms = now_ms;
                    due.push((button, Press::Long));
                }
            } else if matches!(button, Button::Previous | Button::Next)
                && since_fire >= LONG_REPEAT_EVERY_MS
            {
                h.last_fire_ms = now_ms;
                due.push((button, Press::Repeat));
            }
        }
        due
    }

    /// True while any key is held (the host should keep polling).
    pub fn any_held(&self) -> bool {
        self.held.iter().any(Option::is_some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_keys_act_on_the_way_down_and_repeat_while_held() {
        let mut d = PressDetector::new();
        assert_eq!(
            d.down(Button::Next, 1_000, Context::List),
            Some(Press::Short)
        );
        assert!(d.poll(1_300).is_empty(), "not held long enough to repeat");
        assert_eq!(d.poll(1_400), vec![(Button::Next, Press::Repeat)]);
        assert!(d.poll(1_450).is_empty(), "repeats are spaced out");
        assert_eq!(d.poll(1_510), vec![(Button::Next, Press::Repeat)]);
        assert_eq!(d.up(Button::Next), None, "it already acted");
        assert!(!d.any_held());
    }

    #[test]
    fn play_acts_on_release_or_at_the_long_press_threshold() {
        let mut d = PressDetector::new();
        assert_eq!(d.down(Button::Play, 0, Context::List), None);
        assert!(d.poll(200).is_empty());
        assert_eq!(d.up(Button::Play), Some(Press::Short));

        assert_eq!(d.down(Button::Play, 1_000, Context::List), None);
        assert_eq!(d.poll(1_450), vec![(Button::Play, Press::Long)]);
        assert!(d.poll(2_500).is_empty(), "a long press fires once");
        assert_eq!(d.up(Button::Play), None, "no short press after a long one");
    }

    #[test]
    fn transport_keys_skip_on_a_tap_and_seek_when_held() {
        let mut d = PressDetector::new();
        // A tap: skip, on release.
        assert_eq!(d.down(Button::Next, 0, Context::NowPlaying), None);
        assert_eq!(d.up(Button::Next), Some(Press::Short));
        // A hold: seek at the threshold, then keep seeking; never a skip.
        assert_eq!(d.down(Button::Next, 1_000, Context::NowPlaying), None);
        assert_eq!(d.poll(1_450), vec![(Button::Next, Press::Long)]);
        assert!(d.poll(1_600).is_empty());
        assert_eq!(d.poll(1_750), vec![(Button::Next, Press::Repeat)]);
        assert_eq!(
            d.up(Button::Next),
            Some(Press::Release),
            "the place is chosen when the key is let go"
        );
    }

    #[test]
    fn volume_acts_on_the_way_down_everywhere() {
        let mut d = PressDetector::new();
        for ctx in [Context::List, Context::NowPlaying, Context::ScreenOff] {
            assert_eq!(d.down(Button::VolumeUp, 0, ctx), Some(Press::Short));
            assert_eq!(d.up(Button::VolumeUp), None);
        }
    }

    #[test]
    fn a_held_volume_key_speeds_up() {
        let mut d = PressDetector::new();
        assert_eq!(
            d.down(Button::VolumeUp, 0, Context::NowPlaying),
            Some(Press::Short)
        );
        // Polled every 5 ms for seven seconds, as the device does.
        let mut steps_in_half = [0u32; 8];
        for now in (5..=4_000u64).step_by(5) {
            for (button, press) in d.poll(now) {
                assert_eq!((button, press), (Button::VolumeUp, Press::Repeat));
                steps_in_half[((now - 1) / 500) as usize] += 1;
            }
        }
        // Few enough to count at first, then faster and faster.
        assert_eq!(steps_in_half, [1, 5, 8, 18, 20, 20, 20, 20]);
        // With the press itself, the scale of 100 in under four seconds.
        assert!(1 + steps_in_half.iter().sum::<u32>() > 100);
        // Let go and press again: it starts slowly again.
        d.up(Button::VolumeUp);
        d.down(Button::VolumeUp, 7_100, Context::NowPlaying);
        assert!(d.poll(7_400).is_empty());
        assert_eq!(d.poll(7_500).len(), 1);
        assert!(d.poll(7_600).is_empty(), "120 ms apart at first");

        // The list keys keep their one pace however long they are held.
        let mut d = PressDetector::new();
        d.down(Button::Next, 0, Context::List);
        let mut steps = [0u32; 7];
        for now in (5..=7_000u64).step_by(5) {
            steps[((now - 1) / 1_000) as usize] += d.poll(now).len() as u32;
        }
        assert!(steps[1..].iter().all(|n| (9..=10).contains(n)), "{steps:?}");
    }

    /// How many steps a key held for `hold` ms makes, looked at every `look`.
    fn steps_when_held(hold: u64, look: u64) -> usize {
        let mut d = PressDetector::new();
        d.down(Button::VolumeDown, 0, Context::List);
        let looks = (1..).map(|n| n * look).take_while(|&now| now <= hold);
        1 + looks.map(|now| d.poll(now).len()).sum::<usize>()
    }

    #[test]
    fn a_tap_is_one_step_and_slow_drawing_does_not_slow_the_volume() {
        // Any ordinary tap, however lazy.
        for hold in [40, 150, 300, 395] {
            assert_eq!(steps_when_held(hold, 5), 1, "held {hold} ms");
        }
        // Looked at every 5 ms or every 21 ms (a frame on the player), the
        // same hold gives the same volume, give or take the last look.
        for hold in [1_000, 2_000, 3_000, 4_000] {
            let (quick, slow) = (steps_when_held(hold, 5), steps_when_held(hold, 21));
            assert!(quick.abs_diff(slow) <= 1, "{hold} ms: {quick} and {slow}");
        }
        // A frame that hangs is not made up for in one leap.
        let mut d = PressDetector::new();
        d.down(Button::VolumeUp, 0, Context::List);
        for now in (5..=2_000).step_by(5) {
            d.poll(now);
        }
        assert_eq!(d.poll(3_000).len(), VOLUME_CATCH_UP);
        assert!(d.poll(3_010).is_empty(), "the rest is let go");
    }

    #[test]
    fn duplicate_edges_are_ignored() {
        let mut d = PressDetector::new();
        assert_eq!(d.down(Button::Next, 0, Context::List), Some(Press::Short));
        assert_eq!(d.down(Button::Next, 5, Context::List), None);
        assert_eq!(d.up(Button::Next), None);
        assert_eq!(d.up(Button::Next), None, "already up");
    }

    #[test]
    fn volume_keys_always_mean_volume() {
        for ctx in [Context::List, Context::NowPlaying, Context::ScreenOff] {
            for press in [Press::Short, Press::Long, Press::Repeat] {
                assert_eq!(map(Button::VolumeUp, press, ctx), Some(Command::VolumeUp));
                assert_eq!(
                    map(Button::VolumeDown, press, ctx),
                    Some(Command::VolumeDown)
                );
            }
        }
    }

    #[test]
    fn lists_are_driven_by_previous_next_and_play() {
        let l = Context::List;
        assert_eq!(map(Button::Previous, Press::Short, l), Some(Command::Up));
        assert_eq!(map(Button::Next, Press::Repeat, l), Some(Command::Down));
        assert_eq!(map(Button::Play, Press::Short, l), Some(Command::Select));
        assert_eq!(map(Button::Play, Press::Long, l), Some(Command::Back));
    }

    #[test]
    fn the_same_keys_are_transport_on_now_playing_and_with_the_screen_off() {
        for ctx in [Context::NowPlaying, Context::ScreenOff] {
            assert_eq!(
                map(Button::Previous, Press::Short, ctx),
                Some(Command::PreviousTrack)
            );
            assert_eq!(
                map(Button::Next, Press::Short, ctx),
                Some(Command::NextTrack)
            );
            assert_eq!(
                map(Button::Play, Press::Short, ctx),
                Some(Command::PlayPause)
            );
            assert_eq!(map(Button::Next, Press::Long, ctx), Some(Command::Seek(10)));
            assert_eq!(
                map(Button::Previous, Press::Repeat, ctx),
                Some(Command::Seek(-10))
            );
        }
        assert_eq!(
            map(Button::Play, Press::Long, Context::NowPlaying),
            Some(Command::Back)
        );
        assert_eq!(map(Button::Play, Press::Long, Context::ScreenOff), None);
    }

    #[test]
    fn short_power_toggles_the_screen_everywhere() {
        for ctx in [Context::List, Context::NowPlaying, Context::ScreenOff] {
            assert_eq!(
                map(Button::Power, Press::Short, ctx),
                Some(Command::ToggleScreen)
            );
        }
    }
}
