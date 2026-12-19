//! Two outputs and a switch between them: the DAC, and Bluetooth headphones
//! while some are connected.
//!
//! The switch is a flag set from outside (the part of the program that
//! knows what is connected). What happens when it changes:
//!
//! - **Set when a track starts:** the track goes to the other output. If
//!   that will not start, the track plays through the main one and the other
//!   is tried again every couple of seconds, a few times. A try that took
//!   long to fail is not repeated like that, because no music plays while it
//!   lasts: the main output is left to play for a while, through the next
//!   tracks too. Headphones connected afresh are tried at once all the same.
//! - **Set in the middle of a track:** the main output is silenced and the
//!   track carries on through the other.
//! - **Cleared in the middle of a track** (the headphones went away), or the
//!   other output fails: writing fails, which stops playing. The music does
//!   not jump to the main output by itself: nobody asked for sound there.
//!   The next thing played goes to the main output.
//!
//! The level is given to both outputs every time, so whichever plays next
//! is already at the level the listener set.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::engine::{Output, Samples};

/// How many times the other output is tried for one connection before the
/// main one is left to play in peace.
const TRIES: u32 = 5;
/// Seconds of music between those tries.
const TRY_EVERY_S: u64 = 2;
/// A try that fails after longer than this is one the listener has noticed:
/// the Bluetooth service does not answer, and is waited for ten seconds.
const LONG: Duration = Duration::from_secs(1);
/// How long the other output is left alone after such a try.
const REST: Duration = Duration::from_secs(60);

pub struct Routed {
    main: Box<dyn Output>,
    other: Box<dyn Output>,
    /// Set while sound should go to the other output.
    wanted: Arc<AtomicBool>,
    on_other: bool,
    format: Option<(u32, u16, bool)>,
    tries: u32,
    /// Frames still to be written to the main output before the next try.
    next_try: u64,
    /// The other output is not tried before this.
    resting: Option<Instant>,
    long: Duration,
    rest: Duration,
}

impl Routed {
    pub fn new(main: Box<dyn Output>, other: Box<dyn Output>, wanted: Arc<AtomicBool>) -> Routed {
        Routed {
            main,
            other,
            wanted,
            on_other: false,
            format: None,
            tries: 0,
            next_try: 0,
            resting: None,
            long: LONG,
            rest: REST,
        }
    }

    /// Whether the other output is to be left alone for now.
    fn rests(&self) -> bool {
        self.resting.is_some_and(|until| Instant::now() < until)
    }

    /// Nothing is connected, so the next connection gets its tries afresh,
    /// and at once.
    fn forget_tries(&mut self) {
        self.tries = 0;
        self.next_try = 0;
        self.resting = None;
    }

    /// Starts the other output for the current track. Says why not, if not.
    fn take_over(&mut self) -> Result<(), String> {
        let Some((rate, channels, wide)) = self.format else {
            return Err("nothing is playing".into());
        };
        self.tries += 1;
        self.next_try = u64::from(rate) * TRY_EVERY_S;
        let asked = Instant::now();
        if let Err(why) = self.other.start(rate, channels, wide) {
            if asked.elapsed() >= self.long {
                self.resting = Some(Instant::now() + self.rest);
            }
            return Err(why);
        }
        self.resting = None;
        // Whatever the main output still held is not to be heard as well.
        let _ = self.main.pause();
        self.on_other = true;
        Ok(())
    }
}

impl Output for Routed {
    fn start(&mut self, rate: u32, channels: u16, wide: bool) -> Result<(), String> {
        self.format = Some((rate, channels, wide));
        self.on_other = false;
        self.tries = 0;
        self.next_try = 0;
        if !self.wanted.load(Ordering::Relaxed) {
            self.forget_tries();
        } else if !self.rests() {
            match self.take_over() {
                Ok(()) => return Ok(()),
                Err(why) => eprintln!(
                    "sound: Bluetooth is connected but would not take sound ({why}); \
                     playing through the headphone socket"
                ),
            }
        }
        self.main.start(rate, channels, wide)
    }

    fn write(&mut self, samples: Samples<'_>) -> Result<(), String> {
        let wanted = self.wanted.load(Ordering::Relaxed);
        if self.on_other {
            if !wanted {
                self.on_other = false;
                return Err("the Bluetooth device was disconnected".into());
            }
            let wrote = self.other.write(samples);
            if wrote.is_err() {
                self.on_other = false;
            }
            return wrote;
        }
        if !wanted {
            self.forget_tries();
        } else if self.resting.is_none()
            && self.tries < TRIES
            && self.next_try == 0
            && self.take_over().is_ok()
        {
            return self.other.write(samples);
        }
        self.main.write(samples)?;
        let channels = self.format.map_or(1, |(_, channels, _)| channels.max(1));
        let frames = (samples.len() / usize::from(channels)) as u64;
        self.next_try = self.next_try.saturating_sub(frames);
        Ok(())
    }

    fn set_attenuation(&mut self, attenuation: u8) -> Result<(), String> {
        // Both, always: the one that is not playing is the one that plays
        // next, and it must not start at some older level.
        let other = self.other.set_attenuation(attenuation);
        self.main.set_attenuation(attenuation)?;
        other
    }

    fn pause(&mut self) -> Result<(), String> {
        if self.on_other {
            self.other.pause()
        } else {
            self.main.pause()
        }
    }

    fn resume(&mut self) -> Result<(), String> {
        if self.on_other {
            self.other.resume()
        } else {
            self.main.resume()
        }
    }

    fn finish(&mut self) -> Result<(), String> {
        if self.on_other {
            self.other.finish()
        } else {
            self.main.finish()
        }
    }

    fn idle(&mut self) {
        if !self.wanted.load(Ordering::Relaxed) {
            self.forget_tries();
        }
        self.main.idle();
        self.other.idle();
    }

    fn dropouts(&self) -> u32 {
        self.main.dropouts()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    type Log = Arc<Mutex<Vec<String>>>;

    /// Writes down what is asked of it, under a name.
    struct Noting {
        name: &'static str,
        log: Log,
        /// `start` fails this many times before it works.
        refuses: u32,
        /// How long it takes to.
        dawdles: Duration,
        /// `write` fails.
        broken: Arc<AtomicBool>,
    }

    impl Noting {
        fn note(&self, what: String) {
            self.log
                .lock()
                .unwrap()
                .push(format!("{} {what}", self.name));
        }
    }

    impl Output for Noting {
        fn start(&mut self, rate: u32, channels: u16, wide: bool) -> Result<(), String> {
            if self.refuses > 0 {
                self.refuses -= 1;
                std::thread::sleep(self.dawdles);
                self.note("refuses".into());
                return Err("not ready".into());
            }
            self.note(format!("start {rate} {channels} {wide}"));
            Ok(())
        }

        fn write(&mut self, samples: Samples<'_>) -> Result<(), String> {
            if self.broken.load(Ordering::Relaxed) {
                return Err(format!("{} broke", self.name));
            }
            self.note(format!("write {}", samples.len()));
            Ok(())
        }

        fn set_attenuation(&mut self, attenuation: u8) -> Result<(), String> {
            self.note(format!("level {attenuation}"));
            Ok(())
        }

        fn pause(&mut self) -> Result<(), String> {
            self.note("pause".into());
            Ok(())
        }

        fn resume(&mut self) -> Result<(), String> {
            self.note("resume".into());
            Ok(())
        }

        fn finish(&mut self) -> Result<(), String> {
            self.note("finish".into());
            Ok(())
        }
    }

    struct Rig {
        routed: Routed,
        wanted: Arc<AtomicBool>,
        log: Log,
        other_broken: Arc<AtomicBool>,
    }

    impl Rig {
        fn new(other_refuses: u32) -> Rig {
            Rig::slow(other_refuses, Duration::ZERO)
        }

        /// The other output takes `other_dawdles` to refuse.
        fn slow(other_refuses: u32, other_dawdles: Duration) -> Rig {
            let log = Log::default();
            let wanted = Arc::new(AtomicBool::new(false));
            let other_broken = Arc::new(AtomicBool::new(false));
            let main = Noting {
                name: "dac",
                log: log.clone(),
                refuses: 0,
                dawdles: Duration::ZERO,
                broken: Arc::default(),
            };
            let other = Noting {
                name: "bt",
                log: log.clone(),
                refuses: other_refuses,
                dawdles: other_dawdles,
                broken: other_broken.clone(),
            };
            Rig {
                routed: Routed::new(Box::new(main), Box::new(other), wanted.clone()),
                wanted,
                log,
                other_broken,
            }
        }

        /// What has been asked of the outputs since the last call.
        fn seen(&self) -> Vec<String> {
            std::mem::take(&mut *self.log.lock().unwrap())
        }

        fn connect(&self, connected: bool) {
            self.wanted.store(connected, Ordering::Relaxed);
        }
    }

    const BLOCK: [i16; 8] = [0; 8];

    #[test]
    fn with_nothing_connected_everything_goes_to_the_main_output() {
        let mut rig = Rig::new(0);
        rig.routed.set_attenuation(84).unwrap();
        rig.routed.start(44_100, 2, false).unwrap();
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        rig.routed.pause().unwrap();
        rig.routed.resume().unwrap();
        rig.routed.finish().unwrap();
        assert_eq!(
            rig.seen(),
            [
                "bt level 84",
                "dac level 84",
                "dac start 44100 2 false",
                "dac write 8",
                "dac pause",
                "dac resume",
                "dac finish"
            ]
        );
    }

    #[test]
    fn a_track_started_with_headphones_connected_goes_to_them() {
        let mut rig = Rig::new(0);
        rig.connect(true);
        rig.routed.set_attenuation(84).unwrap();
        rig.routed.start(48_000, 2, true).unwrap();
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        rig.routed.pause().unwrap();
        rig.routed.resume().unwrap();
        rig.routed.finish().unwrap();
        assert_eq!(
            rig.seen(),
            [
                "bt level 84",
                "dac level 84",
                "bt start 48000 2 true",
                // Silenced, never started: nothing comes out of the socket.
                "dac pause",
                "bt write 8",
                "bt pause",
                "bt resume",
                "bt finish"
            ]
        );
    }

    #[test]
    fn headphones_connected_in_the_middle_of_a_track_take_it_over() {
        let mut rig = Rig::new(0);
        rig.routed.set_attenuation(60).unwrap();
        rig.routed.start(44_100, 2, false).unwrap();
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        rig.seen();
        rig.connect(true);
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        assert_eq!(
            rig.seen(),
            [
                "bt start 44100 2 false",
                "dac pause",
                "bt write 8",
                "bt write 8"
            ]
        );
    }

    #[test]
    fn headphones_that_go_away_stop_the_music_and_do_not_move_it_to_the_socket() {
        let mut rig = Rig::new(0);
        rig.connect(true);
        rig.routed.set_attenuation(60).unwrap();
        rig.routed.start(44_100, 2, false).unwrap();
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        rig.seen();
        rig.connect(false);
        let why = rig.routed.write(Samples::S16(&BLOCK)).unwrap_err();
        assert_eq!(why, "the Bluetooth device was disconnected");
        assert!(rig.seen().is_empty(), "nothing was written anywhere");

        // What is played next is asked for, and goes to the socket, at the
        // level set.
        rig.routed.set_attenuation(60).unwrap();
        rig.routed.start(44_100, 2, false).unwrap();
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        assert_eq!(
            rig.seen(),
            [
                "bt level 60",
                "dac level 60",
                "dac start 44100 2 false",
                "dac write 8"
            ]
        );
    }

    #[test]
    fn headphones_that_fail_while_playing_stop_the_music() {
        let mut rig = Rig::new(0);
        rig.connect(true);
        rig.routed.start(44_100, 2, false).unwrap();
        rig.other_broken.store(true, Ordering::Relaxed);
        assert_eq!(
            rig.routed.write(Samples::S16(&BLOCK)).unwrap_err(),
            "bt broke"
        );
    }

    #[test]
    fn headphones_not_ready_yet_are_tried_again_while_the_socket_plays() {
        // Not ready for the first two tries, as in the second or two
        // between a device connecting and its sound being set up.
        let mut rig = Rig::new(2);
        rig.connect(true);
        rig.routed.set_attenuation(60).unwrap();
        rig.routed.start(1_000, 2, false).unwrap();
        assert_eq!(
            rig.seen(),
            [
                "bt level 60",
                "dac level 60",
                "bt refuses",
                "dac start 1000 2 false"
            ]
        );
        // Two seconds are 2,000 frames, which are 500 of these blocks.
        for _ in 0..499 {
            rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        }
        assert!(rig.seen().iter().all(|line| line == "dac write 8"));
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        assert_eq!(rig.seen(), ["dac write 8", "bt refuses", "dac write 8"]);
        for _ in 0..500 {
            rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        }
        let seen = rig.seen();
        assert_eq!(
            seen[seen.len() - 3..],
            ["bt start 1000 2 false", "dac pause", "bt write 8"]
        );
    }

    #[test]
    fn headphones_that_never_take_sound_are_given_up_on() {
        let mut rig = Rig::new(u32::MAX);
        rig.connect(true);
        rig.routed.start(1_000, 2, false).unwrap();
        for _ in 0..10_000 {
            rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        }
        let tries = rig.seen().iter().filter(|l| *l == "bt refuses").count();
        assert_eq!(tries, TRIES as usize);
    }

    /// Starts a track, plays three seconds of it, and says what was asked of
    /// the outputs other than the writing.
    fn a_track(rig: &mut Rig) -> Vec<String> {
        rig.routed.start(8, 2, false).unwrap();
        for _ in 0..6 {
            rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        }
        let mut seen = rig.seen();
        seen.retain(|what| !what.contains("write"));
        seen
    }

    #[test]
    fn headphones_that_do_not_answer_are_waited_for_once_and_not_for_every_track() {
        let mut rig = Rig::slow(2, Duration::from_millis(30));
        rig.routed.long = Duration::from_millis(20);
        rig.connect(true);
        assert_eq!(a_track(&mut rig), ["bt refuses", "dac start 8 2 false"]);
        // Left alone, in this track and through the next ones.
        assert_eq!(a_track(&mut rig), ["dac start 8 2 false"]);
        assert_eq!(a_track(&mut rig), ["dac start 8 2 false"]);

        // Switched off and on again with nothing playing: tried at once.
        rig.connect(false);
        rig.routed.idle();
        rig.connect(true);
        assert_eq!(a_track(&mut rig), ["bt refuses", "dac start 8 2 false"]);

        // And once they have been left alone for long enough, at the start
        // of a track and not in the middle of one.
        rig.routed.resting = Some(Instant::now());
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        assert_eq!(rig.seen(), ["dac write 8"]);
        assert_eq!(a_track(&mut rig), ["bt start 8 2 false", "dac pause"]);
        assert!(rig.routed.resting.is_none());
    }
}
