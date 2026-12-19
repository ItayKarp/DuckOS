//! `dacos bt`: the player's Bluetooth looked at and tried from a shell,
//! without the interface.
//!
//! `status` only asks BlueZ what it has. `scan` switches the radio on,
//! searches for a while through the same code the pull-down panel uses,
//! prints what turns up, and leaves the radio as it found it. `connect`
//! connects to one device the same way and watches for a while what BlueZ
//! and the daemons beside it do, which is what there is to go on when a
//! connection goes wrong: the stock system keeps no log.

use std::path::Path;
use std::time::{Duration, Instant};

use dacos_bt::{BluezBluetooth, Bus, Config, Snapshot, snapshot};
use dacos_ui_model::bluetooth::{Bluetooth, Link, Power, State};

fn err(why: dacos_bt::Error) -> String {
    why.to_string()
}

fn look(config: &Config) -> Result<Snapshot, String> {
    let mut bus = Bus::connect(Path::new(&config.socket))
        .map_err(|e| format!("no message bus at {}: {e}", config.socket.display()))?;
    snapshot(&mut bus, &config.adapter).map_err(err)
}

fn print_snapshot(snapshot: &Snapshot) {
    if !snapshot.adapter {
        println!("adapter  none");
        return;
    }
    println!(
        "adapter  \"{}\", {}{}",
        snapshot.alias,
        if snapshot.powered { "on" } else { "off" },
        if snapshot.discovering {
            ", searching"
        } else {
            ""
        }
    );
    println!("devices  {} known to BlueZ", snapshot.devices.len());
    for device in &snapshot.devices {
        let mut notes = Vec::new();
        if device.paired {
            notes.push("remembered");
        }
        if device.connected {
            notes.push("connected");
        }
        if device.plays_sound {
            notes.push("plays sound");
        }
        if !device.named {
            notes.push("no name");
        }
        println!(
            "  {} {}  class {:#08x} {}  {} services  [{}]  \"{}\"",
            if device.listed() { "listed" } else { "hidden" },
            device.address,
            device.class,
            if device.icon.is_empty() {
                "-"
            } else {
                &device.icon
            },
            device.services,
            notes.join(", "),
            device.name
        );
    }
}

/// What BlueZ has, read and nothing else.
pub fn status() -> Result<(), String> {
    let config = Config::default();
    print_snapshot(&look(&config)?);
    Ok(())
}

fn describe(state: &State) -> String {
    let power = match state.power {
        Power::Unavailable => "unavailable",
        Power::Off => "off",
        Power::TurningOn => "turning on",
        Power::On => "on",
    };
    let devices: Vec<String> = state
        .devices
        .iter()
        .map(|d| {
            let link = match d.link {
                Link::New => "new",
                Link::Paired => "remembered",
                Link::Connecting => "connecting",
                Link::Connected => "connected",
                Link::Failed => "failed",
            };
            format!("\"{}\" ({link})", d.name)
        })
        .collect();
    format!(
        "{power}{}; {}",
        if state.scanning { ", searching" } else { "" },
        if devices.is_empty() {
            "no devices".to_owned()
        } else {
            devices.join(", ")
        }
    )
}

/// Radio on, a search of `seconds`, radio back as it was.
pub fn scan(seconds: u64) -> Result<(), String> {
    let config = Config::default();
    let before = look(&config)?;
    println!(
        "before   radio {}",
        if before.powered { "on" } else { "off" }
    );
    let started = Instant::now();
    let mut radio = BluezBluetooth::start(config.clone()).map_err(err)?;
    let mut shown = describe(radio.state());
    println!("{:>6.1} s  {shown}", 0.0);
    radio.set_power(true);
    let mut on_after = None;
    while started.elapsed() < Duration::from_secs(seconds) {
        std::thread::sleep(Duration::from_millis(50));
        radio.tick(50);
        if on_after.is_none() && radio.state().power == Power::On {
            on_after = Some(started.elapsed());
        }
        let now = describe(radio.state());
        if now != shown {
            println!("{:>6.1} s  {now}", started.elapsed().as_secs_f32());
            shown = now;
        }
    }
    match on_after {
        Some(after) => println!("on after {:.2} s", after.as_secs_f32()),
        None => println!("on after never (in {seconds} s)"),
    }
    // Everything BlueZ has now, listed in the panel or not.
    print_snapshot(&look(&config)?);
    if let Some(kb) = crate::selftest::peak_memory_kb() {
        println!("memory   {:.1} MB at most", kb as f64 / 1024.0);
    }
    drop(radio);
    let after = look(&config)?;
    println!(
        "after    radio {}",
        if after.powered { "on" } else { "off" }
    );
    if after.powered != before.powered {
        return Err("the radio was not left as it was found".into());
    }
    Ok(())
}

/// What the daemons are doing, under a heading.
fn print_daemons(when: &str) {
    let doing = dacos_bt::diag::daemons();
    if !doing.is_empty() {
        println!("daemons {when}");
        print!("{doing}");
    }
}

/// Radio on if it is off, the device at `address` connected (paired first
/// if it is new), then `seconds` of watching, then disconnected and the
/// radio back as it was. No sound is sent.
pub fn connect(address: &str, seconds: u64) -> Result<(), String> {
    let config = Config::default();
    let before = look(&config)?;
    println!(
        "before   radio {}",
        if before.powered { "on" } else { "off" }
    );
    print_daemons("before");
    let started = Instant::now();
    let at = |started: Instant| started.elapsed().as_secs_f32();
    let mut radio = BluezBluetooth::start(config.clone()).map_err(err)?;
    let mut shown = describe(radio.state());
    println!("{:>6.1} s  {shown}", 0.0);
    radio.set_power(true);
    // Up to as long as the search runs, for the device to be listed.
    let mut asked = None;
    let mut looked = Instant::now();
    let mut answering = true;
    let mut outcome = None;
    loop {
        std::thread::sleep(Duration::from_millis(50));
        radio.tick(50);
        let now = describe(radio.state());
        if now != shown {
            println!("{:>6.1} s  {now}", at(started));
            shown = now;
        }
        let device = radio.state().devices.iter().find(|d| d.id == address);
        match (asked, device) {
            (None, Some(_)) => {
                println!("{:>6.1} s  asking to connect {address}", at(started));
                radio.connect(address);
                asked = Some(Instant::now());
            }
            (None, None) if started.elapsed() > Duration::from_secs(35) => {
                drop(radio);
                return Err(format!("{address} was not found in 35 s"));
            }
            (Some(_), Some(device)) if outcome.is_none() => match device.link {
                Link::Connected => {
                    outcome = Some(true);
                    println!("{:>6.1} s  connected", at(started));
                    print_daemons("once connected");
                }
                Link::Failed => {
                    outcome = Some(false);
                    println!("{:>6.1} s  could not connect", at(started));
                    print_daemons("after the failure");
                }
                _ => {}
            },
            _ => {}
        }
        // BlueZ asked directly as well, on a connection of its own, so
        // that a silence shows even if the radio code is at fault.
        if asked.is_some() && looked.elapsed() >= Duration::from_secs(3) {
            looked = Instant::now();
            match look(&config) {
                Ok(snapshot) => {
                    let device = snapshot.devices.iter().find(|d| d.address == address);
                    if !answering {
                        println!("{:>6.1} s  BlueZ answers again", at(started));
                    }
                    answering = true;
                    println!(
                        "{:>6.1} s  BlueZ: radio {}, device {}",
                        at(started),
                        if snapshot.powered { "on" } else { "off" },
                        match device {
                            Some(d) if d.connected => "connected",
                            Some(_) => "not connected",
                            None => "not known",
                        }
                    );
                }
                Err(why) => {
                    println!("{:>6.1} s  BlueZ: {why}", at(started));
                    if answering {
                        print_daemons("while BlueZ does not answer");
                    }
                    answering = false;
                }
            }
        }
        if asked.is_some_and(|asked| asked.elapsed() >= Duration::from_secs(seconds)) {
            break;
        }
    }
    println!("{:>6.1} s  disconnecting", at(started));
    radio.disconnect(address);
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
        radio.tick(50);
    }
    println!("{:>6.1} s  {}", at(started), describe(radio.state()));
    if let Some(kb) = crate::selftest::peak_memory_kb() {
        println!("memory   {:.1} MB at most", kb as f64 / 1024.0);
    }
    drop(radio);
    print_daemons("after");
    let after = look(&config)?;
    print_snapshot(&after);
    if after.powered != before.powered {
        return Err("the radio was not left as it was found".into());
    }
    match outcome {
        Some(true) => Ok(()),
        Some(false) => Err("the device could not be connected".into()),
        None => Err(format!("no outcome in {seconds} s")),
    }
}

/// Radio on if it is off, the device at `address` connected, and a steady
/// tone played to it for `seconds` through the output `dacos run` uses, at
/// `volume` on the 0 to 100 scale. Then disconnected and the radio back as
/// it was. Says what BlueALSA offers and whether it took the sound at the
/// speed it plays.
pub fn tone(address: &str, seconds: u64, volume: u8) -> Result<(), String> {
    sound_check(address, volume, Check::Tone(seconds))
}

/// Five short tones, each higher than the last, each reached another way.
/// How many the owner hears says which ways of cutting sound short the
/// player's BlueALSA plays on after:
///
/// 1. a start, as the plain tone;
/// 2. a track cut short and the next started, as DACOS does it now;
/// 3. a pause of a second and a half;
/// 4. the end of a track, and the next a second in coming;
/// 5. the line closed, as after a long pause, and opened again.
///
/// Twice before (2026-12-19) the owner heard the first two only: the third
/// then came after a second of nothing sent, and a gap in the sound sent
/// loses the sound, whatever BlueALSA is told and wherever the volume is
/// set. Now silence is sent wherever there is no music, and all five of
/// these are things `dacos run` does.
pub fn skips(address: &str, volume: u8) -> Result<(), String> {
    sound_check(address, volume, Check::Skips)
}

#[derive(Clone, Copy)]
enum Check {
    Tone(u64),
    Skips,
}

/// The five tones' pitches: a rising chord, easy to count.
const PITCHES: [f64; 5] = [440.0, 554.4, 659.3, 880.0, 1108.7];

fn sound_check(address: &str, volume: u8, check: Check) -> Result<(), String> {
    use dacos_audio::{Output, Samples, volume};
    use dacos_bt::{BluealsaOutput, Bus, SoundConfig};

    const RATE: u32 = 44_100;
    let config = Config::default();
    let before = look(&config)?;
    let started = Instant::now();
    let at = |started: Instant| started.elapsed().as_secs_f32();
    let mut radio = BluezBluetooth::start(config.clone()).map_err(err)?;
    radio.set_power(true);
    let mut asked = false;
    loop {
        std::thread::sleep(Duration::from_millis(50));
        radio.tick(50);
        let link = radio
            .state()
            .devices
            .iter()
            .find(|d| d.id == address)
            .map(|d| d.link);
        match link {
            Some(Link::Connected) => break,
            Some(Link::Failed) => {
                drop(radio);
                return Err("the device could not be connected".into());
            }
            Some(_) if !asked => {
                println!("{:>6.1} s  asking to connect {address}", at(started));
                radio.connect(address);
                asked = true;
            }
            _ => {}
        }
        if started.elapsed() > Duration::from_secs(60) {
            drop(radio);
            return Err(format!("{address} was not connected in 60 s"));
        }
    }
    println!("{:>6.1} s  connected", at(started));

    // The tone, in a function of its own so that whatever happens the
    // radio is put back afterwards.
    let play = |radio: &mut BluezBluetooth| -> Result<(), String> {
        let sound = SoundConfig::default();
        let mut output = BluealsaOutput::new(sound.clone());
        output.set_attenuation(volume::attenuation(volume))?;
        // The sound side of a connection is set up a moment after it.
        let trying = Instant::now();
        loop {
            match output.start(RATE, 2, false) {
                Ok(()) => break,
                Err(why) if trying.elapsed() > Duration::from_secs(20) => return Err(why),
                Err(why) => {
                    println!("{:>6.1} s  not yet: {why}", at(started));
                    std::thread::sleep(Duration::from_millis(250));
                    radio.tick(250);
                }
            }
        }
        if let Ok(mut bus) = Bus::connect(&sound.socket)
            && let Ok(all) = dacos_bt::sound::pcms(&mut bus, sound.call)
        {
            for pcm in all {
                println!(
                    "         BlueALSA has {} ({}, {}): {}, {} Hz, {} channels, format {:#06x}, volume {:?}",
                    pcm.path,
                    pcm.transport,
                    pcm.mode,
                    pcm.codec,
                    pcm.rate,
                    pcm.channels,
                    pcm.format,
                    pcm.volume
                );
            }
        }
        // A tone of `seconds`, a quarter of full scale (about as strong as
        // loud music), faded in and out.
        let tone = |output: &mut BluealsaOutput,
                    radio: &mut BluezBluetooth,
                    pitch: f64,
                    seconds: f64|
         -> Result<(), String> {
            let total = (seconds * f64::from(RATE)) as u64;
            let mut block = vec![0i16; 2 * RATE as usize / 10];
            let mut frame = 0u64;
            while frame < total {
                for pair in block.chunks_mut(2) {
                    let phase = frame as f64 * pitch * std::f64::consts::TAU / f64::from(RATE);
                    let edge = frame.min(total.saturating_sub(frame)) as f64;
                    let fade = (edge / (f64::from(RATE) * 0.05)).min(1.0);
                    pair.fill((phase.sin() * 0.25 * fade * 32_767.0) as i16);
                    frame += 1;
                }
                output.write(Samples::S16(&block))?;
                radio.tick(100);
            }
            Ok(())
        };
        let Check::Tone(seconds) = check else {
            let quiet = |radio: &mut BluezBluetooth, ms: u32| {
                std::thread::sleep(Duration::from_millis(ms.into()));
                radio.tick(ms);
            };
            println!(
                "{:>6.1} s  five tones at volume {volume} of 100",
                at(started)
            );
            println!("{:>6.1} s  1: a start", at(started));
            tone(&mut output, radio, PITCHES[0], 1.5)?;
            println!("{:>6.1} s  2: cut short, the next started", at(started));
            output.pause()?;
            output.start(RATE, 2, false)?;
            tone(&mut output, radio, PITCHES[1], 1.5)?;
            println!("{:>6.1} s  3: paused for a second and a half", at(started));
            output.pause()?;
            quiet(radio, 1_500);
            output.resume()?;
            tone(&mut output, radio, PITCHES[2], 1.5)?;
            println!(
                "{:>6.1} s  4: the track ended, the next a second in coming",
                at(started)
            );
            output.finish()?;
            quiet(radio, 1_000);
            output.start(RATE, 2, false)?;
            tone(&mut output, radio, PITCHES[3], 1.5)?;
            println!(
                "{:>6.1} s  5: the line closed and opened again",
                at(started)
            );
            output.finish()?;
            quiet(radio, 600);
            output.hang_up();
            quiet(radio, 1_000);
            output.start(RATE, 2, false)?;
            tone(&mut output, radio, PITCHES[4], 1.5)?;
            output.finish()?;
            // What BlueALSA holds is played out, with silence behind it.
            quiet(radio, 600);
            println!("{:>6.1} s  all five were taken", at(started));
            return Ok(());
        };
        println!(
            "{:>6.1} s  playing a 440 Hz tone for {seconds} s at volume {volume} of 100",
            at(started)
        );
        // A quarter of full scale, about as strong as loud music, faded in.
        let began = Instant::now();
        let mut block = vec![0i16; 2 * RATE as usize / 10];
        let total = seconds * u64::from(RATE);
        let mut frame = 0u64;
        while frame < total {
            for pair in block.chunks_mut(2) {
                let phase = frame as f64 * 440.0 * std::f64::consts::TAU / f64::from(RATE);
                let fade = (frame as f64 / (f64::from(RATE) * 0.3)).min(1.0);
                let sample = (phase.sin() * 0.25 * fade * 32_767.0) as i16;
                pair.fill(sample);
                frame += 1;
            }
            output.write(Samples::S16(&block)).map_err(|why| {
                format!(
                    "{why}, after {:.1} s of sound had been taken in {:.1} s",
                    frame as f64 / f64::from(RATE) - 0.1,
                    began.elapsed().as_secs_f32()
                )
            })?;
            radio.tick(100);
        }
        output.finish()?;
        // What BlueALSA holds is played out, with silence behind it.
        std::thread::sleep(Duration::from_millis(600));
        radio.tick(600);
        println!(
            "{:>6.1} s  {seconds} s of sound were taken in {:.1} s",
            at(started),
            began.elapsed().as_secs_f32()
        );
        Ok(())
    };
    let played = play(&mut radio);
    if let Err(why) = &played {
        println!("{:>6.1} s  no sound: {why}", at(started));
        print_daemons("after the failure");
    }

    radio.disconnect(address);
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
        radio.tick(50);
    }
    if let Some(kb) = crate::selftest::peak_memory_kb() {
        println!("memory   {:.1} MB at most", kb as f64 / 1024.0);
    }
    drop(radio);
    let after = look(&config)?;
    print_snapshot(&after);
    if after.powered != before.powered {
        return Err("the radio was not left as it was found".into());
    }
    played
}
