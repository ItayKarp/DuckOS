//! Two outputs and a switch between them: the DAC, and Bluetooth headphones
//! while some are connected.
//!
//! The switch ([`Switch`]) is set from outside, by the part of the program
//! that knows what is connected. What happens when it changes:
//!
//! - **To the other output, when a track starts:** the track goes there. If
//!   that will not start, the track waits (see below) and does not play out
//!   of a socket with nobody at it. Only a try that took long to fail (the
//!   Bluetooth service does not answer) leaves the main output to play for a
//!   while, through the next tracks too. Headphones connected afresh are
//!   tried at once all the same.
//! - **To the other output, in the middle of a track:** the main output is
//!   silenced and the track carries on through the other. Until that takes
//!   sound the main one goes on, and the other is tried a few times.
//! - **Back to the main one in the middle of a track** (the headphones went
//!   away): the track stays where it is, paused. The music does not jump to
//!   the main output by itself: nobody asked for sound there. Asked for
//!   again, it goes on through the main output.
//! - **The other output takes no sound although something is connected**
//!   (seen with AirPods after a long pause, and when a line breaks off): the
//!   music waits at its place, and if that does not pass by itself, whoever
//!   sees to the connection is asked to put it right ([`Switch::ask`]).
//! - **Moving** (one Bluetooth device is being let go for another, which
//!   takes some seconds): the music waits at its place and carries on
//!   through the new device once that takes sound. If the new one does not
//!   come, the music stays where it is, paused, until it is asked for again.
//!
//! Each output has a level of its own. Both are given every time, so
//! whichever plays next is already at its level, and the main one stays at
//! its own until the other has taken the sound.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

use dacos_ui_model::Balance;

use crate::engine::{Output, Ready, Samples};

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
/// How long a connected device may take to be ready for sound, while the
/// music waits for it, before its sound is asked to be put right.
const SOON: Duration = Duration::from_secs(3);
/// And how long until somebody has taken that up, before the music stops
/// waiting.
const SETTLE: Duration = Duration::from_secs(10);
/// How often it is tried in that time.
const SETTLE_EVERY: Duration = Duration::from_millis(300);

/// Which way the sound goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goes {
    Main,
    Other,
    /// From one device of the other output to another, which is not there
    /// yet.
    Moving,
}

/// Says which way the sound goes, from one thread to another.
///
/// And one word the other way: that something is connected and takes no
/// sound.
#[derive(Debug, Default)]
pub struct Switch {
    goes: AtomicU8,
    asked: AtomicBool,
}

impl Switch {
    pub fn set(&self, goes: Goes) {
        self.goes.store(goes as u8, Ordering::SeqCst);
    }

    pub fn get(&self) -> Goes {
        match self.goes.load(Ordering::SeqCst) {
            1 => Goes::Other,
            2 => Goes::Moving,
            _ => Goes::Main,
        }
    }

    /// Asks for the sound of what is connected to be put right.
    pub fn ask(&self) {
        self.asked.store(true, Ordering::SeqCst);
    }

    /// Whether that has been asked and nobody has taken it up yet.
    pub fn unheeded(&self) -> bool {
        self.asked.load(Ordering::SeqCst)
    }

    /// Whether that has been asked, which is then taken up.
    pub fn take_asked(&self) -> bool {
        self.asked.swap(false, Ordering::SeqCst)
    }
}

/// Where the current track is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum On {
    Main,
    Other,
    /// On neither: it waits for a device to take it.
    Waiting {
        /// Since when one has been connected and has not, once one is; and
        /// if it has been asked to be put right, since then.
        since: Option<Instant>,
        /// That has been asked, and nothing has come of it yet.
        asked: bool,
        /// The next time it is tried.
        next: Instant,
    },
    /// On neither: the device is not there, or did not come.
    Nowhere,
}

impl On {
    fn waiting() -> On {
        On::Waiting {
            since: None,
            asked: false,
            next: Instant::now(),
        }
    }
}

const MOVES: &str = "it goes to another Bluetooth device";

pub struct Routed {
    main: Box<dyn Output>,
    other: Box<dyn Output>,
    switch: Arc<Switch>,
    on: On,
    format: Option<(u32, u16, bool)>,
    tries: u32,
    /// Frames still to be written to the main output before the next try.
    next_try: u64,
    /// The other output is not tried before this.
    resting: Option<Instant>,
    long: Duration,
    rest: Duration,
    soon: Duration,
    settle: Duration,
    settle_every: Duration,
}

impl Routed {
    pub fn new(main: Box<dyn Output>, other: Box<dyn Output>, switch: Arc<Switch>) -> Routed {
        Routed {
            main,
            other,
            switch,
            on: On::Main,
            format: None,
            tries: 0,
            next_try: 0,
            resting: None,
            long: LONG,
            rest: REST,
            soon: SOON,
            settle: SETTLE,
            settle_every: SETTLE_EVERY,
        }
    }

    /// Asks for silent devices to be put right after this long.
    #[must_use]
    pub fn asking_after(mut self, soon: Duration) -> Routed {
        self.soon = soon;
        self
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
        // An old wish is not to be taken up now that there is sound.
        self.switch.take_asked();
        // Whatever the main output still held is not to be heard as well.
        let _ = self.main.pause();
        self.on = On::Other;
        Ok(())
    }

    /// Keeps the track where it is until a device takes it. The old line is
    /// let go of here too: it may still look alive for a moment, and the
    /// track must not go on down it.
    fn hold(&mut self, why: &str) {
        if !matches!(self.on, On::Waiting { .. }) {
            eprintln!("sound: {why}; the music waits");
        }
        self.other.release();
        let _ = self.main.pause();
        self.forget_tries();
        self.on = On::waiting();
    }

    fn give_up(&mut self, why: String) -> Ready {
        eprintln!("sound: {why}; the music is paused where it was");
        self.on = On::Nowhere;
        Ready::Lost(why)
    }
}

impl Output for Routed {
    fn start(&mut self, rate: u32, channels: u16, wide: bool) -> Result<(), String> {
        self.format = Some((rate, channels, wide));
        match self.switch.get() {
            Goes::Moving => {
                self.hold(MOVES);
                return Ok(());
            }
            // Another track while one is waited for: that waits as well.
            Goes::Other if matches!(self.on, On::Waiting { .. }) => return Ok(()),
            Goes::Other => {
                self.on = On::Main;
                self.tries = 0;
                self.next_try = 0;
                if !self.rests() {
                    match self.take_over() {
                        Ok(()) => return Ok(()),
                        Err(why) if self.resting.is_some() => eprintln!(
                            "sound: Bluetooth is connected but does not answer ({why}); \
                             playing through the headphone socket"
                        ),
                        Err(why) => {
                            self.hold(&format!("connected, but taking no sound ({why})"));
                            return Ok(());
                        }
                    }
                }
            }
            Goes::Main => {
                self.on = On::Main;
                self.forget_tries();
            }
        }
        self.main.start(rate, channels, wide)
    }

    fn ready(&mut self) -> Ready {
        let goes = self.switch.get();
        match self.on {
            On::Main => Ready::Yes,
            On::Other => match goes {
                Goes::Other => Ready::Yes,
                Goes::Moving => {
                    self.hold(MOVES);
                    Ready::NotYet
                }
                Goes::Main => {
                    self.other.release();
                    self.give_up("the Bluetooth device was disconnected".into())
                }
            },
            On::Nowhere => Ready::Lost("the Bluetooth device is not connected".into()),
            On::Waiting { since, asked, next } => match goes {
                Goes::Moving => {
                    // Under way. What comes of it has its own time.
                    self.on = On::waiting();
                    Ready::NotYet
                }
                Goes::Main => self.give_up("the Bluetooth device is not connected".into()),
                Goes::Other => {
                    let now = Instant::now();
                    let since = since.unwrap_or(now);
                    if now < next {
                        return Ready::NotYet;
                    }
                    let Err(why) = self.take_over() else {
                        eprintln!("sound: the music goes on over Bluetooth");
                        return Ready::Yes;
                    };
                    let waited = since.elapsed();
                    // One that took long to say no, or that nobody puts
                    // right. Not the main output instead: the music was
                    // meant for Bluetooth, and nobody asked for it there.
                    // Asked for again, it may have it.
                    let unheeded = asked && self.switch.unheeded();
                    if self.resting.is_some() || (unheeded && waited >= self.settle) {
                        self.resting = Some(Instant::now() + self.rest);
                        return self.give_up(why);
                    }
                    // Again, too, if it was taken up and has not helped:
                    // there is more than one way to put it right, and after
                    // the last the device is let go.
                    let ask = !unheeded && waited >= self.soon;
                    if ask {
                        self.switch.ask();
                    }
                    self.on = On::Waiting {
                        since: Some(if ask { now } else { since }),
                        asked: asked || ask,
                        next: Instant::now() + self.settle_every,
                    };
                    Ready::NotYet
                }
            },
        }
    }

    fn write(&mut self, samples: Samples<'_>) -> Result<(), String> {
        let goes = self.switch.get();
        match self.on {
            On::Other => {
                // Gone between two blocks is for `ready` to say.
                if goes != Goes::Main
                    && let Err(why) = self.other.write(samples)
                {
                    // This block of the music goes with the line. Whether
                    // the device is being let go for another, is going, or
                    // only lost its sound shows in a moment.
                    match self.switch.get() {
                        Goes::Moving => self.hold(MOVES),
                        _ => self.hold(&why),
                    }
                }
                return Ok(());
            }
            On::Waiting { .. } | On::Nowhere => {
                return Err("no Bluetooth device is taking sound".into());
            }
            On::Main => {}
        }
        if goes != Goes::Other {
            self.forget_tries();
        } else if self.resting.is_none() && self.tries < TRIES && self.next_try == 0 {
            if self.take_over().is_ok() {
                return self.other.write(samples);
            }
            if self.tries == TRIES {
                self.switch.ask();
            }
        }
        self.main.write(samples)?;
        let channels = self.format.map_or(1, |(_, channels, _)| channels.max(1));
        let frames = (samples.len() / usize::from(channels)) as u64;
        self.next_try = self.next_try.saturating_sub(frames);
        Ok(())
    }

    fn set_attenuation(&mut self, attenuation: u8) -> Result<(), String> {
        self.set_attenuations(attenuation, attenuation)
    }

    fn set_attenuations(&mut self, main: u8, other: u8) -> Result<(), String> {
        // Both, always: the one that is not playing is the one that plays
        // next, and it must not start at some older level.
        let other = self.other.set_attenuation(other);
        self.main.set_attenuation(main)?;
        other
    }

    fn set_balance(&mut self, balance: Balance) {
        self.main.set_balance(balance);
        self.other.set_balance(balance);
    }

    fn on_main(&self) -> bool {
        self.on == On::Main
    }

    fn pause(&mut self) -> Result<(), String> {
        match self.on {
            On::Main => self.main.pause(),
            On::Other => self.other.pause(),
            On::Waiting { .. } | On::Nowhere => Ok(()),
        }
    }

    fn resume(&mut self) -> Result<(), String> {
        match self.on {
            On::Main => self.main.resume(),
            On::Other => self.other.resume(),
            On::Waiting { .. } => Ok(()),
            // Asked for again: it goes wherever sound goes now, the socket
            // too.
            On::Nowhere => match self.format {
                Some((rate, channels, wide)) => self.start(rate, channels, wide),
                None => Ok(()),
            },
        }
    }

    fn finish(&mut self) -> Result<(), String> {
        match self.on {
            On::Main => self.main.finish(),
            On::Other => self.other.finish(),
            On::Waiting { .. } | On::Nowhere => Ok(()),
        }
    }

    fn release(&mut self) {
        self.other.release();
        self.main.release();
    }

    fn idle(&mut self) {
        let goes = self.switch.get();
        if goes == Goes::Main {
            self.forget_tries();
        }
        match self.on {
            // Gone while the music is paused: it keeps its place.
            On::Other if goes == Goes::Main => {
                self.other.release();
                self.on = On::Nowhere;
            }
            // Moved while it is paused: it goes on at the new device.
            On::Other if goes == Goes::Moving => self.hold(MOVES),
            // Nobody waits for it now, so no time passes.
            On::Waiting { .. } => self.on = On::waiting(),
            _ => {}
        }
        self.main.idle();
        self.other.idle();
    }

    fn exact(&self) -> bool {
        self.on_main() && self.main.exact()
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

        fn release(&mut self) {
            self.note("release".into());
        }
    }

    struct Rig {
        routed: Routed,
        switch: Arc<Switch>,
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
            let switch = Arc::new(Switch::default());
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
                routed: Routed::new(Box::new(main), Box::new(other), switch.clone()),
                switch,
                log,
                other_broken,
            }
        }

        /// What has been asked of the outputs since the last call.
        fn seen(&self) -> Vec<String> {
            std::mem::take(&mut *self.log.lock().unwrap())
        }

        fn connect(&self, connected: bool) {
            self.switch
                .set(if connected { Goes::Other } else { Goes::Main });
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
        // Gone between two blocks, and then it is asked.
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        assert_eq!(
            rig.routed.ready(),
            Ready::Lost("the Bluetooth device was disconnected".into())
        );
        assert!(matches!(rig.routed.ready(), Ready::Lost(_)), "it stays so");
        assert_eq!(rig.seen(), ["bt release"], "nothing was written anywhere");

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
    fn a_line_that_breaks_off_holds_the_music_until_it_is_there_again() {
        let mut rig = on_bluetooth();
        rig.other_broken.store(true, Ordering::Relaxed);
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        assert_eq!(rig.seen(), ["bt release", "dac pause"], "never the socket");
        rig.other_broken.store(false, Ordering::Relaxed);
        assert_eq!(rig.routed.ready(), Ready::Yes);
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        assert_eq!(
            rig.seen(),
            ["bt start 44100 2 false", "dac pause", "bt write 8"]
        );
        assert!(!rig.switch.take_asked(), "it passed by itself");
    }

    #[test]
    fn headphones_that_go_away_during_a_pause_leave_the_music_at_its_place() {
        let mut rig = on_bluetooth();
        rig.routed.pause().unwrap();
        rig.connect(false);
        rig.routed.idle();
        rig.seen();
        // Play: the socket is where sound goes now.
        rig.routed.resume().unwrap();
        assert_eq!(rig.routed.ready(), Ready::Yes);
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        assert_eq!(rig.seen(), ["dac start 44100 2 false", "dac write 8"]);
    }

    /// Asked whether it is ready until it says something else than "not
    /// yet", or the sound has been asked to be put right.
    fn waits(rig: &mut Rig) -> Option<Ready> {
        for _ in 0..1_000 {
            match rig.routed.ready() {
                Ready::NotYet if rig.switch.take_asked() => return None,
                Ready::NotYet => std::thread::sleep(Duration::from_millis(1)),
                other => return Some(other),
            }
        }
        panic!("for ever");
    }

    #[test]
    fn connected_headphones_that_take_no_sound_are_asked_to_be_put_right() {
        // As the AirPods were on the player: connected, and no line.
        let mut rig = Rig::new(u32::MAX);
        rig.routed.settle_every = Duration::ZERO;
        rig.routed.soon = Duration::from_millis(20);
        rig.connect(true);
        rig.routed.start(44_100, 2, false).unwrap();
        assert_eq!(waits(&mut rig), None, "asked");
        // Somebody sees to it, in vain; it is asked again.
        rig.switch.set(Goes::Moving);
        assert_eq!(rig.routed.ready(), Ready::NotYet);
        rig.connect(true);
        assert_eq!(waits(&mut rig), None, "asked again");
        // And lets them go: paused, and the socket is not used unasked.
        rig.connect(false);
        assert!(matches!(waits(&mut rig), Some(Ready::Lost(_))));
        assert!(!rig.seen().iter().any(|what| what.starts_with("dac start")));
        rig.routed.resume().unwrap();
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        assert_eq!(rig.seen(), ["dac start 44100 2 false", "dac write 8"]);
    }

    #[test]
    fn headphones_connected_in_the_middle_of_a_track_are_tried_while_the_socket_plays() {
        // Not ready for the first try, as in the second or two between a
        // device connecting and its sound being set up.
        let mut rig = Rig::new(1);
        rig.routed.start(1_000, 2, false).unwrap();
        rig.connect(true);
        rig.seen();
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        assert_eq!(rig.seen(), ["bt refuses", "dac write 8"]);
        // Two seconds are 2,000 frames, which are 500 of these blocks.
        for _ in 0..499 {
            rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        }
        assert!(rig.seen().iter().all(|line| line == "dac write 8"));
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        assert_eq!(
            rig.seen(),
            ["bt start 1000 2 false", "dac pause", "bt write 8"]
        );
    }

    #[test]
    fn headphones_that_never_take_sound_are_not_tried_for_ever_while_the_socket_plays() {
        let mut rig = Rig::new(u32::MAX);
        rig.routed.start(1_000, 2, false).unwrap();
        rig.connect(true);
        for _ in 0..10_000 {
            rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        }
        let tries = rig.seen().iter().filter(|l| *l == "bt refuses").count();
        assert_eq!(tries, TRIES as usize);
        assert!(rig.switch.take_asked(), "and asked to be put right");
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

    /// A track playing through Bluetooth.
    fn on_bluetooth() -> Rig {
        let mut rig = Rig::new(0);
        rig.routed.settle_every = Duration::ZERO;
        rig.connect(true);
        rig.routed.start(44_100, 2, false).unwrap();
        assert_eq!(rig.routed.ready(), Ready::Yes);
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        rig.seen();
        rig
    }

    #[test]
    fn moved_to_another_device_the_music_waits_and_goes_on_there() {
        let mut rig = on_bluetooth();
        rig.switch.set(Goes::Moving);
        for _ in 0..3 {
            assert_eq!(rig.routed.ready(), Ready::NotYet);
        }
        assert_eq!(rig.seen(), ["bt release", "dac pause"], "nothing is played");
        rig.connect(true);
        assert_eq!(rig.routed.ready(), Ready::Yes);
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        assert_eq!(
            rig.seen(),
            ["bt start 44100 2 false", "dac pause", "bt write 8"]
        );
    }

    #[test]
    fn a_device_that_goes_in_the_middle_of_a_block_is_no_error_while_moving() {
        let mut rig = on_bluetooth();
        rig.switch.set(Goes::Moving);
        rig.other_broken.store(true, Ordering::Relaxed);
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        assert_eq!(rig.routed.ready(), Ready::NotYet);
    }

    #[test]
    fn a_track_started_while_moving_waits_too() {
        let mut rig = on_bluetooth();
        rig.switch.set(Goes::Moving);
        rig.routed.start(48_000, 2, true).unwrap();
        assert_eq!(rig.routed.ready(), Ready::NotYet);
        rig.connect(true);
        // And another one, chosen as the device has just connected.
        rig.routed.start(96_000, 2, true).unwrap();
        assert_eq!(rig.routed.ready(), Ready::Yes);
        let mut seen = rig.seen();
        seen.retain(|what| what.contains("start"));
        assert_eq!(seen, ["bt start 96000 2 true"], "never the socket");
    }

    #[test]
    fn a_move_that_comes_to_nothing_leaves_the_music_to_be_asked_for_again() {
        let mut rig = on_bluetooth();
        rig.switch.set(Goes::Moving);
        assert_eq!(rig.routed.ready(), Ready::NotYet);
        rig.connect(false);
        assert!(matches!(rig.routed.ready(), Ready::Lost(_)));
        assert!(matches!(rig.routed.ready(), Ready::Lost(_)), "it stays so");
        assert_eq!(rig.seen(), ["bt release", "dac pause"], "never the socket");
        // Asked for again, it is: the socket is where sound goes now.
        rig.routed.resume().unwrap();
        assert_eq!(rig.routed.ready(), Ready::Yes);
        rig.routed.write(Samples::S16(&BLOCK)).unwrap();
        assert_eq!(rig.seen(), ["dac start 44100 2 false", "dac write 8"]);
    }

    #[test]
    fn the_new_device_is_tried_until_it_takes_sound_but_not_for_ever() {
        let mut rig = Rig::new(0);
        rig.routed.settle_every = Duration::ZERO;
        rig.routed.soon = Duration::from_millis(20);
        rig.routed.settle = Duration::from_millis(40);
        rig.routed.other = Box::new(Noting {
            name: "bt",
            log: rig.log.clone(),
            refuses: u32::MAX,
            dawdles: Duration::from_millis(5),
            broken: Arc::default(),
        });
        rig.switch.set(Goes::Moving);
        rig.routed.start(44_100, 2, false).unwrap();
        rig.connect(true);
        let mut asked = 0;
        while rig.routed.ready() == Ready::NotYet {
            asked += 1;
            assert!(asked < 100, "for ever");
        }
        assert!(asked > 1, "more than one try");
        assert!(matches!(rig.routed.ready(), Ready::Lost(_)));
        assert!(!rig.seen().iter().any(|what| what.starts_with("dac start")));
        // Nobody could put it right, so asked for again it is not waited
        // for once more: the socket has it.
        rig.routed.resume().unwrap();
        assert_eq!(rig.routed.ready(), Ready::Yes);
        assert_eq!(rig.seen(), ["dac start 44100 2 false"]);
    }

    #[test]
    fn moved_while_paused_the_music_goes_on_at_the_new_device() {
        let mut rig = on_bluetooth();
        rig.routed.pause().unwrap();
        rig.switch.set(Goes::Moving);
        rig.routed.idle();
        rig.connect(true);
        rig.routed.idle();
        assert_eq!(rig.seen(), ["bt pause", "bt release", "dac pause"]);
        rig.routed.resume().unwrap();
        assert_eq!(rig.routed.ready(), Ready::Yes);
        // Started and not resumed: the new one may take another rate.
        assert_eq!(rig.seen(), ["bt start 44100 2 false", "dac pause"]);
    }
}
