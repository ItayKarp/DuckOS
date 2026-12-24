//! The keys are the music's, and the lists are the finger's.
//!
//! The device has six keys. Previous, Play and Next mean the same on every
//! screen and with the screen off, so that they can be pressed without
//! looking; nothing in a list moves by them (the owner, 2026-12-23: "it
//! doesnt move in lists its purely for songs"). All input is reduced to a
//! small vocabulary of [`Command`]s. The mapping is that of
//! docs/software-architecture.md §11.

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

/// Which keys do something while the screen is off. Power always does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DarkButtons {
    #[default]
    All,
    Volume,
    None,
}

impl DarkButtons {
    pub const ALL: [DarkButtons; 3] = [DarkButtons::All, DarkButtons::Volume, DarkButtons::None];

    /// Its name in Settings, and in the file it is kept in.
    pub fn name(self) -> &'static str {
        match self {
            DarkButtons::All => "All Buttons",
            DarkButtons::Volume => "Volume Only",
            DarkButtons::None => "None",
        }
    }

    pub fn named(name: &str) -> Option<DarkButtons> {
        Self::ALL.into_iter().find(|which| which.name() == name)
    }

    /// Whether this press is to do anything.
    pub fn lets(self, button: Button, press: Press) -> bool {
        match button {
            Button::Power => true,
            // Letting go ends what was begun while the screen was on.
            _ if press == Press::Release => true,
            Button::VolumeUp | Button::VolumeDown => self != DarkButtons::None,
            Button::Previous | Button::Play | Button::Next => self == DarkButtons::All,
        }
    }
}

/// What pressing Play twice, quickly, does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DoublePress {
    /// Two single presses, each at once.
    #[default]
    Off,
    Like,
    Shuffle,
}

impl DoublePress {
    pub const ALL: [DoublePress; 3] = [DoublePress::Off, DoublePress::Like, DoublePress::Shuffle];

    /// Its name in Settings, and in the file it is kept in.
    pub fn name(self) -> &'static str {
        match self {
            DoublePress::Off => "Off",
            DoublePress::Like => "Like Song",
            DoublePress::Shuffle => "Shuffle",
        }
    }

    pub fn named(name: &str) -> Option<DoublePress> {
        Self::ALL.into_iter().find(|which| which.name() == name)
    }

    pub(crate) fn command(self) -> Option<Command> {
        match self {
            DoublePress::Off => None,
            DoublePress::Like => Some(Command::LikeOnly),
            DoublePress::Shuffle => Some(Command::Shuffle),
        }
    }
}

/// The second press comes within this long after the first was let go. A
/// single one waits for it that long, if two are to mean something.
pub const DOUBLE_PRESS_MS: u32 = 350;

/// Everything the interface can be asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Command {
    /// Up, Down and Select go through a list row by row. No key has them:
    /// see [`walk`].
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
    /// Likes it, and never takes a like back: pressed in a pocket, there is
    /// no telling which it would be. Play pressed twice may have it.
    LikeOnly,
    /// Shuffle, or in order again. Play pressed twice may have it.
    Shuffle,
    /// Opens what can be said about the song that is on: like it, hide it,
    /// hide its artist, or keep it out of its mix. No key has it.
    SongMenu,
}

/// What a key does.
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

        (Previous, Press::Short, _) => C::PreviousTrack,
        (Next, Press::Short, _) => C::NextTrack,
        (Previous, Press::Long | Press::Repeat, _) => C::Seek(-10),
        (Next, Press::Long | Press::Repeat, _) => C::Seek(10),
        (Play, Press::Short, _) => C::PlayPause,
        (Play, Press::Long, Context::List | Context::NowPlaying) => C::Back,
        (Play, _, _) => return None,
    })
}

/// Goes through lists without a finger: Previous and Next move the focus and
/// Play chooses, and elsewhere the keys do what they do. For tests, and for
/// the demos and measurements that run by themselves. The player's own keys
/// go by [`map`].
pub fn walk(button: Button, press: Press, context: Context) -> Option<Command> {
    use Button::*;
    Some(match (button, press, context) {
        (Previous, Press::Short | Press::Repeat, Context::List) => Command::Up,
        (Next, Press::Short | Press::Repeat, Context::List) => Command::Down,
        (Play, Press::Short, Context::List) => Command::Select,
        _ => return map(button, press, context),
    })
}

/// Hold a key this long for a long press.
pub const LONG_PRESS_MS: u64 = 450;
/// A held volume key starts repeating after this long.
pub const REPEAT_DELAY_MS: u64 = 400;
/// It speeds up: (held this long, a step this often). A tap
/// is one step and nothing more happens until [`REPEAT_DELAY_MS`]; then a
/// few steps slow enough to count, and from about a second and a half on
/// the scale runs: end to end in under four seconds.
pub const VOLUME_REPEAT: [(u64, u64); 3] = [(0, 120), (900, 60), (1_600, 25)];
/// The most steps one look at the keys may make up for. A screen that takes
/// 20 ms to draw must not slow the volume down, and one that hangs must not
/// make it jump.
const VOLUME_CATCH_UP: usize = 4;

/// How often a volume key held for `held_for_ms` repeats.
fn repeat_every(held_for_ms: u64) -> u64 {
    let mut stages = VOLUME_REPEAT.iter().rev();
    let stage = stages.find(|&&(from, _)| held_for_ms >= from);
    stage.unwrap_or(&VOLUME_REPEAT[0]).1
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
/// The volume keys act the moment they go down and repeat while held. The
/// others have a long press, and act on release or at the long-press
/// threshold, whichever comes first.
///
/// The caller supplies the time, so the same code runs on the device and in
/// tests.
#[derive(Debug, Clone, Default)]
pub struct PressDetector {
    held: [Option<Held>; 6],
}

fn acts_on_down(button: Button) -> bool {
    matches!(button, Button::VolumeUp | Button::VolumeDown)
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
    pub fn down(&mut self, button: Button, now_ms: u64) -> Option<Press> {
        let slot = Self::slot(button);
        if self.held[slot].is_some() {
            return None; // already down: ignore a duplicate edge
        }
        let fired_on_down = acts_on_down(button);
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
            if h.fired_on_down {
                // Each step is due a set time after the one before it was
                // due, not after it was noticed: the keys are looked at once
                // a frame, which is slower than the fastest steps.
                let mut steps = 0;
                loop {
                    let every = repeat_every(h.last_fire_ms - h.since_ms);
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
    fn play_acts_on_release_or_at_the_long_press_threshold() {
        let mut d = PressDetector::new();
        assert_eq!(d.down(Button::Play, 0), None);
        assert!(d.poll(200).is_empty());
        assert_eq!(d.up(Button::Play), Some(Press::Short));

        assert_eq!(d.down(Button::Play, 1_000), None);
        assert_eq!(d.poll(1_450), vec![(Button::Play, Press::Long)]);
        assert!(d.poll(2_500).is_empty(), "a long press fires once");
        assert_eq!(d.up(Button::Play), None, "no short press after a long one");
    }

    #[test]
    fn transport_keys_skip_on_a_tap_and_seek_when_held() {
        let mut d = PressDetector::new();
        // A tap: skip, on release.
        assert_eq!(d.down(Button::Next, 0), None);
        assert_eq!(d.up(Button::Next), Some(Press::Short));
        // A hold: seek at the threshold, then keep seeking; never a skip.
        assert_eq!(d.down(Button::Next, 1_000), None);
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
    fn volume_acts_on_the_way_down() {
        let mut d = PressDetector::new();
        assert_eq!(d.down(Button::VolumeUp, 0), Some(Press::Short));
        assert_eq!(d.up(Button::VolumeUp), None);
    }

    #[test]
    fn a_held_volume_key_speeds_up() {
        let mut d = PressDetector::new();
        assert_eq!(d.down(Button::VolumeUp, 0), Some(Press::Short));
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
        d.down(Button::VolumeUp, 7_100);
        assert!(d.poll(7_400).is_empty());
        assert_eq!(d.poll(7_500).len(), 1);
        assert!(d.poll(7_600).is_empty(), "120 ms apart at first");
    }

    /// How many steps a key held for `hold` ms makes, looked at every `look`.
    fn steps_when_held(hold: u64, look: u64) -> usize {
        let mut d = PressDetector::new();
        d.down(Button::VolumeDown, 0);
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
        d.down(Button::VolumeUp, 0);
        for now in (5..=2_000).step_by(5) {
            d.poll(now);
        }
        assert_eq!(d.poll(3_000).len(), VOLUME_CATCH_UP);
        assert!(d.poll(3_010).is_empty(), "the rest is let go");
    }

    #[test]
    fn duplicate_edges_are_ignored() {
        let mut d = PressDetector::new();
        assert_eq!(d.down(Button::Next, 0), None);
        assert_eq!(d.down(Button::Next, 5), None);
        assert_eq!(d.up(Button::Next), Some(Press::Short));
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
    fn a_walk_goes_through_lists_and_leaves_the_rest_to_the_keys() {
        let l = Context::List;
        assert_eq!(walk(Button::Previous, Press::Short, l), Some(Command::Up));
        assert_eq!(walk(Button::Next, Press::Repeat, l), Some(Command::Down));
        assert_eq!(walk(Button::Play, Press::Short, l), Some(Command::Select));
        assert_eq!(walk(Button::Play, Press::Long, l), Some(Command::Back));
        let next = walk(Button::Next, Press::Short, Context::NowPlaying);
        assert_eq!(next, Some(Command::NextTrack));
    }

    #[test]
    fn previous_play_and_next_are_the_musics_on_every_screen() {
        for ctx in [Context::List, Context::NowPlaying, Context::ScreenOff] {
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
        for ctx in [Context::List, Context::NowPlaying] {
            assert_eq!(map(Button::Play, Press::Long, ctx), Some(Command::Back));
        }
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
