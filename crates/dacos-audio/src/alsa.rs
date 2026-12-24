//! The player's sound card, through the system's ALSA library.
//!
//! `libasound` is loaded when the output is opened, not linked: the build for
//! the player has no copy of it to link against, and the one on the player
//! is the one that matches its kernel. A dozen functions are looked up by
//! name.
//!
//! What works on the Variations V1 (heard on the owner's unit, 2026-12-19):
//! `DOP_EN` off, `Output Port Switch` 2, the two volume controls, `Mute
//! Output` off, then 16-bit or 24-bit samples to `hw:0,0` at the file's own
//! rate. The kernel drivers do the rest. See docs/hardware.md §7.

use std::ffi::{CStr, CString, c_char, c_int, c_long, c_uint, c_ulong, c_void};
use std::time::{Duration, Instant};

use dacos_ui_model::{Balance, DacFilter};

use crate::engine::{Output, Samples};
use crate::filter::{Filter, Given};
use crate::volume;

/// The port the stock player selects; both jacks are fed from it.
const PORT_HEADSET: c_long = 2;
const PORT_NONE: c_long = 0;
/// How much sound the card holds ahead: a tenth of a second.
const LATENCY_US: c_uint = 100_000;

const SND_PCM_STREAM_PLAYBACK: c_int = 0;
/// Open without waiting for another program to let go of the device.
const SND_PCM_NONBLOCK: c_int = 1;
const SND_PCM_FORMAT_S16_LE: c_int = 2;
const SND_PCM_FORMAT_S24_LE: c_int = 6;
const SND_PCM_ACCESS_RW_INTERLEAVED: c_int = 3;
const SND_CTL_ELEM_IFACE_MIXER: c_int = 2;

type Pcm = *mut c_void;
type Ctl = *mut c_void;
type ElemValue = *mut c_void;

/// The functions used, as found in the loaded library.
struct Lib {
    handle: *mut c_void,
    pcm_open: unsafe extern "C" fn(*mut Pcm, *const c_char, c_int, c_int) -> c_int,
    pcm_set_params: unsafe extern "C" fn(Pcm, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int,
    pcm_writei: unsafe extern "C" fn(Pcm, *const c_void, c_ulong) -> c_long,
    pcm_nonblock: unsafe extern "C" fn(Pcm, c_int) -> c_int,
    pcm_recover: unsafe extern "C" fn(Pcm, c_int, c_int) -> c_int,
    pcm_prepare: unsafe extern "C" fn(Pcm) -> c_int,
    pcm_drop: unsafe extern "C" fn(Pcm) -> c_int,
    pcm_drain: unsafe extern "C" fn(Pcm) -> c_int,
    pcm_hw_free: unsafe extern "C" fn(Pcm) -> c_int,
    pcm_close: unsafe extern "C" fn(Pcm) -> c_int,
    strerror: unsafe extern "C" fn(c_int) -> *const c_char,
    ctl_open: unsafe extern "C" fn(*mut Ctl, *const c_char, c_int) -> c_int,
    ctl_close: unsafe extern "C" fn(Ctl) -> c_int,
    ctl_elem_write: unsafe extern "C" fn(Ctl, ElemValue) -> c_int,
    value_malloc: unsafe extern "C" fn(*mut ElemValue) -> c_int,
    value_free: unsafe extern "C" fn(ElemValue),
    value_set_interface: unsafe extern "C" fn(ElemValue, c_int),
    value_set_name: unsafe extern "C" fn(ElemValue, *const c_char),
    value_set_integer: unsafe extern "C" fn(ElemValue, c_uint, c_long),
    value_set_boolean: unsafe extern "C" fn(ElemValue, c_uint, c_long),
}

impl Lib {
    fn load() -> Result<Lib, String> {
        let mut handle = std::ptr::null_mut();
        for name in [c"libasound.so.2", c"libasound.so"] {
            // SAFETY: a valid C string; RTLD_NOW so missing symbols show here.
            handle = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW) };
            if !handle.is_null() {
                break;
            }
        }
        if handle.is_null() {
            return Err("the system's sound library (libasound) was not found".into());
        }
        macro_rules! find {
            ($name:literal) => {{
                // SAFETY: `handle` is a loaded library and the name a C string.
                let symbol = unsafe { libc::dlsym(handle, $name.as_ptr()) };
                if symbol.is_null() {
                    return Err(format!("the sound library has no {:?}", $name));
                }
                // SAFETY: the symbol is the libasound function of this name,
                // whose C signature is the field's type (alsa-lib's public,
                // stable interface).
                unsafe { std::mem::transmute::<*mut c_void, _>(symbol) }
            }};
        }
        Ok(Lib {
            handle,
            pcm_open: find!(c"snd_pcm_open"),
            pcm_set_params: find!(c"snd_pcm_set_params"),
            pcm_writei: find!(c"snd_pcm_writei"),
            pcm_nonblock: find!(c"snd_pcm_nonblock"),
            pcm_recover: find!(c"snd_pcm_recover"),
            pcm_prepare: find!(c"snd_pcm_prepare"),
            pcm_drop: find!(c"snd_pcm_drop"),
            pcm_drain: find!(c"snd_pcm_drain"),
            pcm_hw_free: find!(c"snd_pcm_hw_free"),
            pcm_close: find!(c"snd_pcm_close"),
            strerror: find!(c"snd_strerror"),
            ctl_open: find!(c"snd_ctl_open"),
            ctl_close: find!(c"snd_ctl_close"),
            ctl_elem_write: find!(c"snd_ctl_elem_write"),
            value_malloc: find!(c"snd_ctl_elem_value_malloc"),
            value_free: find!(c"snd_ctl_elem_value_free"),
            value_set_interface: find!(c"snd_ctl_elem_value_set_interface"),
            value_set_name: find!(c"snd_ctl_elem_value_set_name"),
            value_set_integer: find!(c"snd_ctl_elem_value_set_integer"),
            value_set_boolean: find!(c"snd_ctl_elem_value_set_boolean"),
        })
    }

    fn error(&self, what: &str, code: c_int) -> String {
        // SAFETY: snd_strerror returns a static C string for any code.
        let text = unsafe { CStr::from_ptr((self.strerror)(code)) };
        format!("{what}: {}", text.to_string_lossy())
    }
}

impl Drop for Lib {
    fn drop(&mut self) {
        // SAFETY: the handle came from dlopen and nothing uses it after this.
        unsafe { libc::dlclose(self.handle) };
    }
}

/// How the playback device is set up for a track of another rate, width or
/// channel count than the one before. Which is better on the player is
/// what `dacos ratetest` is for: see docs/software-architecture.md §8.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateChange {
    /// Closed and opened again.
    Reopen,
    /// Kept open and set up again: its set-up freed, a new one made.
    KeepOpen,
}

/// The sound card: its controls, and its playback device while a track plays.
pub struct AlsaOutput {
    // Dropped last: the fields above it hold pointers into the library.
    pcm: Pcm,
    ctl: Ctl,
    device: CString,
    channels: u16,
    wide: bool,
    /// What the playback device is set up for now.
    set_up: Option<(u32, u16, bool)>,
    rate_change: RateChange,
    /// What the last start did, step by step, and how long each took.
    steps: Vec<(&'static str, Duration)>,
    dropouts: u32,
    balance: Balance,
    filter: Given,
    lib: Lib,
}

impl AlsaOutput {
    /// Opens the card's controls, silences it and selects the headphone
    /// port. The playback device is opened when the first track starts.
    pub fn open(card: &str, device: &str) -> Result<AlsaOutput, String> {
        let lib = Lib::load()?;
        let card_name = CString::new(card).map_err(|_| "a card name with a zero byte")?;
        let mut ctl: Ctl = std::ptr::null_mut();
        // SAFETY: `ctl` is a valid place for the handle; the name is a C string.
        let code = unsafe { (lib.ctl_open)(&mut ctl, card_name.as_ptr(), 0) };
        if code < 0 {
            return Err(lib.error(&format!("opening the controls of {card}"), code));
        }
        let mut output = AlsaOutput {
            pcm: std::ptr::null_mut(),
            ctl,
            device: CString::new(device).map_err(|_| "a device name with a zero byte")?,
            channels: 2,
            wide: false,
            set_up: None,
            rate_change: RateChange::Reopen,
            steps: Vec::new(),
            dropouts: 0,
            balance: Balance::default(),
            filter: Given::new(Filter::new(DacFilter::default(), false)),
            lib,
        };
        // Silent first, then the route: nothing is heard until a level is set.
        output.set_attenuation(volume::SILENT)?;
        output.control("Mute Output", Value::Switch(true))?;
        output.control("DOP_EN", Value::Switch(false))?;
        output.control("Output Port Switch", Value::Number(PORT_HEADSET))?;
        Ok(output)
    }

    /// The DAC is to be as `wanted` says, from the next sound on.
    pub fn with_filter(mut self, wanted: Filter) -> AlsaOutput {
        self.filter = Given::new(wanted);
        self
    }

    /// Gives the card the filter if another has been chosen. The driver
    /// remembers it from track to track. Music does not stop for one that
    /// the card will not have.
    fn follow_filter(&mut self) {
        if let Some(number) = self.filter.due()
            && let Err(why) = self.control("Digital Filter", Value::Number(c_long::from(number)))
        {
            eprintln!("sound: {why}");
        }
        if let Some(on) = self.filter.nos_due()
            && let Err(why) = self.control("NOS_EN", Value::Switch(on))
        {
            eprintln!("sound: {why}");
        }
    }

    /// The same between two blocks of a track. The driver waits 150 ms before
    /// it changes NOS, longer than the card has sound for: that is a short
    /// silence, and not the last sound over again or a click.
    fn follow_filter_playing(&mut self) -> Result<(), String> {
        if !self.filter.nos_waits() {
            self.follow_filter();
            return Ok(());
        }
        self.control("Mute Output", Value::Switch(true))?;
        self.follow_filter();
        self.control("Mute Output", Value::Switch(false))
    }

    pub fn set_rate_change(&mut self, way: RateChange) {
        self.rate_change = way;
    }

    /// What the last [`Output::start`] did, step by step, with how long each
    /// step took.
    pub fn steps(&self) -> &[(&'static str, Duration)] {
        &self.steps
    }

    /// Runs `step`, noting how long it took under `name`.
    fn timed<T>(&mut self, name: &'static str, step: impl FnOnce(&mut Self) -> T) -> T {
        let began = Instant::now();
        let done = step(self);
        self.steps.push((name, began.elapsed()));
        done
    }

    /// Sets the open device up for this rate, width and channel count.
    fn set_params(&mut self, rate: u32, channels: u16, wide: bool) -> c_int {
        let format = if wide {
            SND_PCM_FORMAT_S24_LE
        } else {
            SND_PCM_FORMAT_S16_LE
        };
        // No resampling by the library: the card runs at the file's rate or not at all.
        // SAFETY: an open handle and plain numbers.
        unsafe {
            (self.lib.pcm_set_params)(
                self.pcm,
                format,
                SND_PCM_ACCESS_RW_INTERLEAVED,
                c_uint::from(channels),
                rate,
                0,
                LATENCY_US,
            )
        }
    }

    fn cannot_play(&self, rate: u32, channels: u16, wide: bool, code: c_int) -> String {
        self.lib.error(
            &format!(
                "the card will not play {rate} Hz, {channels} channels, {} bit",
                if wide { 24 } else { 16 }
            ),
            code,
        )
    }

    /// The device kept open and set up again for another kind of track.
    /// False if it would not be: it is then to be closed and opened.
    fn set_up_again(&mut self, rate: u32, channels: u16, wide: bool) -> bool {
        // SAFETY: an open handle, drained: in the state its set-up may be freed.
        let freed = self.timed("free", |o| unsafe { (o.lib.pcm_hw_free)(o.pcm) });
        if freed < 0 {
            return false;
        }
        let mut code = self.timed("set up", |o| o.set_params(rate, channels, wide));
        if code == -libc::EBUSY {
            // The audio port refuses while its last stop is unfinished.
            std::thread::sleep(Duration::from_millis(20));
            code = self.timed("set up again", |o| o.set_params(rate, channels, wide));
        }
        code >= 0
    }

    fn control(&mut self, name: &str, value: Value) -> Result<(), String> {
        let c_name = CString::new(name).map_err(|_| "a control name with a zero byte")?;
        let mut element: ElemValue = std::ptr::null_mut();
        // SAFETY: the element is allocated by the library, filled through its
        // own setters, written and freed, all while `ctl` is open.
        unsafe {
            if (self.lib.value_malloc)(&mut element) < 0 || element.is_null() {
                return Err("no memory for a control value".into());
            }
            (self.lib.value_set_interface)(element, SND_CTL_ELEM_IFACE_MIXER);
            (self.lib.value_set_name)(element, c_name.as_ptr());
            match value {
                Value::Number(n) => (self.lib.value_set_integer)(element, 0, n),
                Value::Switch(on) => (self.lib.value_set_boolean)(element, 0, c_long::from(on)),
            }
            let code = (self.lib.ctl_elem_write)(self.ctl, element);
            (self.lib.value_free)(element);
            if code < 0 {
                return Err(self.lib.error(&format!("setting {name:?}"), code));
            }
        }
        Ok(())
    }

    /// Opens the playback device and sets it up for this kind of track.
    fn open_pcm(&mut self, rate: u32, channels: u16, wide: bool) -> Result<(), String> {
        // The stock player selects the port before every open.
        self.control("Output Port Switch", Value::Number(PORT_HEADSET))?;
        let mut pcm: Pcm = std::ptr::null_mut();
        // SAFETY: `pcm` is a valid place for the handle; the name is a C string.
        // Opened without waiting: if another program has the device (the
        // stock player keeps it while its own music is playing or paused),
        // a plain open would sit here for ever.
        let code = unsafe {
            (self.lib.pcm_open)(
                &mut pcm,
                self.device.as_ptr(),
                SND_PCM_STREAM_PLAYBACK,
                SND_PCM_NONBLOCK,
            )
        };
        if code == -libc::EBUSY {
            return Err("the sound device is in use by another program".into());
        }
        if code < 0 {
            return Err(self.lib.error("opening the playback device", code));
        }
        self.pcm = pcm;
        // From here on, writes wait for room: that is what paces playing.
        // SAFETY: an open handle.
        unsafe { (self.lib.pcm_nonblock)(pcm, 0) };
        let code = self.set_params(rate, channels, wide);
        if code < 0 {
            let why = self.cannot_play(rate, channels, wide, code);
            self.close_pcm();
            return Err(why);
        }
        Ok(())
    }

    fn close_pcm(&mut self) {
        if !self.pcm.is_null() {
            // SAFETY: an open handle, not used again.
            unsafe { (self.lib.pcm_close)(self.pcm) };
            self.pcm = std::ptr::null_mut();
            self.set_up = None;
        }
    }
}

enum Value {
    Number(c_long),
    Switch(bool),
}

impl Output for AlsaOutput {
    fn start(&mut self, rate: u32, channels: u16, wide: bool) -> Result<(), String> {
        self.steps.clear();
        self.follow_filter();
        if self.set_up == Some((rate, channels, wide)) {
            // The same kind of track as the last: carry on with the device.
            // SAFETY: an open handle.
            self.timed("prepare", |o| unsafe { (o.lib.pcm_prepare)(o.pcm) });
            return self.timed("unmute", |o| o.control("Mute Output", Value::Switch(false)));
        }
        if !self.pcm.is_null() {
            // A track of another kind after one that ran to its end: that
            // one's last tenth of a second is still in the card, and is
            // played out first. After a skip or a pause it was dropped
            // already, and this returns at once.
            // SAFETY: an open handle.
            self.timed("drain", |o| unsafe { (o.lib.pcm_drain)(o.pcm) });
        }
        self.timed("mute", |o| o.control("Mute Output", Value::Switch(true)))?;
        let kept = !self.pcm.is_null()
            && self.rate_change == RateChange::KeepOpen
            && self.set_up_again(rate, channels, wide);
        if !kept {
            self.timed("close", |o| o.close_pcm());
            self.timed("open", |o| o.open_pcm(rate, channels, wide))?;
        }
        self.channels = channels;
        self.wide = wide;
        self.set_up = Some((rate, channels, wide));
        self.timed("unmute", |o| o.control("Mute Output", Value::Switch(false)))
    }

    fn write(&mut self, samples: Samples<'_>) -> Result<(), String> {
        if self.pcm.is_null() {
            return Err("the playback device is not open".into());
        }
        self.follow_filter_playing()?;
        let (mut at, bytes_a_sample, len): (*const u8, usize, usize) = match (samples, self.wide) {
            (Samples::S16(s), false) => (s.as_ptr().cast(), 2, s.len()),
            (Samples::S24(s), true) => (s.as_ptr().cast(), 4, s.len()),
            _ => return Err("samples of another width than the card was set up for".into()),
        };
        let channels = usize::from(self.channels.max(1));
        let mut frames = len / channels;
        while frames > 0 {
            // SAFETY: `at` points at `frames` whole frames of the caller's
            // slice, in the format the device was set up for.
            let wrote = unsafe { (self.lib.pcm_writei)(self.pcm, at.cast(), frames as c_ulong) };
            if wrote < 0 {
                // The card ran dry (or the system slept): start it again.
                self.dropouts += 1;
                // SAFETY: an open handle.
                let code = unsafe { (self.lib.pcm_recover)(self.pcm, wrote as c_int, 1) };
                if code < 0 {
                    return Err(self.lib.error("writing to the card", code));
                }
                continue;
            }
            let wrote = (wrote as usize).min(frames);
            frames -= wrote;
            // SAFETY: stays inside the slice: `wrote` frames were consumed.
            at = unsafe { at.add(wrote * channels * bytes_a_sample) };
        }
        Ok(())
    }

    /// The card itself is opened, at the track's own rate and width and with
    /// resampling forbidden, and the level of each side is set in the DAC. What the DAC
    /// then does with its filter comes after the samples.
    fn exact(&self) -> bool {
        self.set_up.is_some()
    }

    fn set_attenuation(&mut self, attenuation: u8) -> Result<(), String> {
        let [left, right] = volume::sides(attenuation, self.balance.quieter());
        self.control("Left Playback Volume", Value::Number(left.into()))?;
        self.control("Right Playback Volume", Value::Number(right.into()))
    }

    fn set_balance(&mut self, balance: Balance) {
        self.balance = balance;
    }

    fn pause(&mut self) -> Result<(), String> {
        self.control("Mute Output", Value::Switch(true))?;
        if !self.pcm.is_null() {
            // SAFETY: an open handle. Drops what is buffered and stops.
            unsafe { (self.lib.pcm_drop)(self.pcm) };
        }
        Ok(())
    }

    fn resume(&mut self) -> Result<(), String> {
        self.follow_filter();
        if !self.pcm.is_null() {
            // SAFETY: an open handle.
            unsafe { (self.lib.pcm_prepare)(self.pcm) };
        }
        self.control("Mute Output", Value::Switch(false))
    }

    fn finish(&mut self) -> Result<(), String> {
        if !self.pcm.is_null() {
            // SAFETY: an open handle. Waits for the buffer to play out.
            unsafe { (self.lib.pcm_drain)(self.pcm) };
        }
        Ok(())
    }

    fn dropouts(&self) -> u32 {
        self.dropouts
    }
}

impl Drop for AlsaOutput {
    fn drop(&mut self) {
        // Leave the card quiet and routed nowhere, as the stock player does
        // when it stops. The volume is left turned down, never at 0 (which
        // is full volume): whatever plays next must set its own.
        let _ = self.control("Mute Output", Value::Switch(true));
        self.close_pcm();
        let _ = self.set_attenuation(volume::attenuation(1));
        let _ = self.control("Output Port Switch", Value::Number(PORT_NONE));
        let _ = self.control("Mute Output", Value::Switch(false));
        // SAFETY: an open handle, not used again.
        unsafe { (self.lib.ctl_close)(self.ctl) };
    }
}
