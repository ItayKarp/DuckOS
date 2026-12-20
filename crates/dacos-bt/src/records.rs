//! Whether a device takes its volume from the player, read from what it
//! says of itself.
//!
//! **BlueZ's own answers are no guide.** The player's BlueZ (5.54) shows a
//! `Volume` on every stream, whatever the device; setting it is answered
//! with success before anything is sent, and reading it back gives what was
//! written (read out of its program, 2026-12-20). What a device can really
//! do is in the service records it gives when it is paired, which BlueZ
//! keeps in a file for each device. The one that counts is its "remote
//! control target" record: the side that takes commands.
//!
//! Three things in it decide:
//!
//! - **The version.** A volume can be sent from AVRCP 1.4 on. To anything
//!   older BlueZ sends nothing, and says nothing.
//! - **Category 2, "amplifier"**: the device has a volume to set.
//! - **Category 1, "player"**: the device says it plays music itself. BlueZ
//!   then asks it what it is playing before anything else, one question at
//!   a time, and waits 10 s for each answer, twice. The owner's JBL Charge 5
//!   says it is a player and never answers: for 40 s no volume reached it,
//!   and then all those asked for meanwhile did, in 0.4 s, up to the loudest
//!   and down again (recorded on the player, 2026-12-20).

use std::path::Path;

/// "Remote control target", the service class of the record looked for.
const TARGET: u128 = uuid16(0x110c);
/// "Remote control", the profile whose version is looked for.
const REMOTE_CONTROL: u128 = uuid16(0x110e);

const SERVICE_CLASSES: u16 = 0x0001;
const PROFILES: u16 = 0x0009;
const FEATURES: u16 = 0x0311;

const PLAYER: u16 = 1 << 0;
const AMPLIFIER: u16 = 1 << 1;

/// The first version of AVRCP with a volume that can be sent.
const SENDS_VOLUME: u16 = 0x0104;

/// A short UUID as the long one it stands for.
const fn uuid16(short: u16) -> u128 {
    ((short as u128) << 96) | 0x0000_0000_0000_1000_8000_0080_5f9b_34fb
}

/// How the level is to be set for a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Its own volume can be set from the player, and is taken at once.
    OnTheDevice,
    /// The sound is scaled and the device's volume is left alone, for this
    /// reason.
    InTheSound(&'static str),
}

/// How to set the level for a BlueZ device (`/org/bluez/hci0/dev_...`),
/// from the records BlueZ keeps under `kept`. With any doubt the sound is
/// scaled, which works with everything.
pub fn level_for(kept: &Path, device: &str) -> Level {
    let Some((_, address)) = device.rsplit_once("/dev_") else {
        return Level::InTheSound("it is not known which device it is");
    };
    let address = address.replace('_', ":");
    // One folder for each adapter; the player has one.
    let text = std::fs::read_dir(kept)
        .into_iter()
        .flatten()
        .flatten()
        .find_map(|adapter| {
            std::fs::read_to_string(adapter.path().join("cache").join(&address)).ok()
        });
    match text {
        Some(text) => level_from(&text),
        None => Level::InTheSound("nothing is kept of what it can do"),
    }
}

/// The same, from the text of one device's file.
fn level_from(text: &str) -> Level {
    let records = text
        .lines()
        .skip_while(|line| line.trim() != "[ServiceRecords]")
        .skip(1)
        .take_while(|line| !line.trim_start().starts_with('['))
        .filter_map(|line| bytes(line.split_once('=')?.1.trim()));
    let mut what = None;
    for record in records {
        if let Some(target) = target(&record) {
            what = Some(target);
            break;
        }
    }
    let Some((version, features)) = what else {
        return Level::InTheSound("it takes no commands");
    };
    if version < SENDS_VOLUME || features & AMPLIFIER == 0 {
        Level::InTheSound("it takes no volume from a player")
    } else if features & PLAYER != 0 {
        Level::InTheSound("it says it is a player too, and BlueZ would hold volumes back")
    } else {
        Level::OnTheDevice
    }
}

/// The version and features of a remote control target, if the record is one.
fn target(record: &[u8]) -> Option<(u16, u16)> {
    let (Element::List(mut left), _) = element(record)? else {
        return None;
    };
    let (mut is_target, mut version, mut features) = (false, 0, 0);
    while !left.is_empty() {
        let (Element::Number(attribute), rest) = element(left)? else {
            return None;
        };
        let (value, rest) = element(rest)?;
        left = rest;
        match (u16::try_from(attribute).ok()?, value) {
            (SERVICE_CLASSES, Element::List(mut classes)) => {
                while !classes.is_empty() {
                    let (class, rest) = element(classes)?;
                    is_target |= matches!(class, Element::Uuid(TARGET));
                    classes = rest;
                }
            }
            (PROFILES, Element::List(mut profiles)) => {
                while !profiles.is_empty() {
                    let (profile, rest) = element(profiles)?;
                    profiles = rest;
                    if let Element::List(pair) = profile
                        && let (Element::Uuid(REMOTE_CONTROL), pair) = element(pair)?
                        && let (Element::Number(number), _) = element(pair)?
                    {
                        version = u16::try_from(number).ok()?;
                    }
                }
            }
            (FEATURES, Element::Number(number)) => features = u16::try_from(number).ok()?,
            _ => {}
        }
    }
    is_target.then_some((version, features))
}

/// One piece of a service record, as much of it as is needed here.
enum Element<'a> {
    Number(u64),
    Uuid(u128),
    List(&'a [u8]),
    Other,
}

/// Takes one element off the front: a byte with its kind (the upper five
/// bits) and its size (the lower three), perhaps a length, then the value.
/// The bytes came from the device over the air, so every length is checked.
fn element(bytes: &[u8]) -> Option<(Element<'_>, &[u8])> {
    let (&head, rest) = bytes.split_first()?;
    let (kind, size) = (head >> 3, head & 7);
    let (length, rest) = match size {
        // Kind 0 is "nothing", with no value at all.
        0 if kind == 0 => (0, rest),
        0..=4 => (1usize << size, rest),
        _ => {
            let (length, rest) = rest.split_at_checked(1 << (size - 5))?;
            (usize::try_from(number(length)).ok()?, rest)
        }
    };
    let (value, rest) = rest.split_at_checked(length)?;
    let element = match kind {
        1 if length <= 8 => Element::Number(number(value) as u64),
        3 => match length {
            2 => Element::Uuid(uuid16(number(value) as u16)),
            4 => Element::Uuid((number(value) << 96) | uuid16(0)),
            16 => Element::Uuid(number(value)),
            _ => return None,
        },
        6 => Element::List(value),
        _ => Element::Other,
    };
    Some((element, rest))
}

/// Up to 16 bytes, the first one the highest.
fn number(bytes: &[u8]) -> u128 {
    bytes.iter().fold(0, |n, b| n << 8 | u128::from(*b))
}

/// Bytes written as two hex digits each.
fn bytes(hex: &str) -> Option<Vec<u8>> {
    hex.as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the owner's JBL Charge 5 and AirPods say of themselves as
    /// targets (and the JBL as a controller, which is not to be taken for
    /// it), as BlueZ kept it on the player.
    const JBL_CONTROLLER: &str = "35640900000A00010005090001350619110E19110F0900043510350619010009001735061900170901040900053503191002090006350909656E09006A09010009000808FF0900093508350619110E0901060901002509415652435020435400090311090003";
    const JBL: &str = "35610900000A00010006090001350319110C0900043510350619010009001735061900170901040900053503191002090006350909656E09006A09010009000808FF0900093508350619110E0901060901002509415652435020544700090311090003";
    const AIRPODS: &str = "35870900000A4F49110C090001350319110C0900020A000000000900043510350619010009001735061900170901040900053503191002090006352409656E09006A09010009667209006A09011009646509006A090120096A6109006A09013009000808FF0900093508350619110E090105090100250C415652435020546172676574090311090002";

    fn file(records: &[&str]) -> String {
        let mut text = "[General]\nName=x\n\n[ServiceRecords]\n".to_owned();
        for (n, record) in records.iter().enumerate() {
            text += &format!("0x{n:08X}={record}\n");
        }
        text + "\n[Endpoints]\n01=01:00:ffff0228\n"
    }

    #[test]
    fn the_jbl_is_left_alone_and_the_airpods_are_set() {
        assert_eq!(target(&bytes(JBL).unwrap()), Some((0x0106, 3)));
        assert_eq!(target(&bytes(AIRPODS).unwrap()), Some((0x0105, 2)));
        assert_eq!(target(&bytes(JBL_CONTROLLER).unwrap()), None);
        assert!(matches!(
            level_from(&file(&[JBL_CONTROLLER, JBL])),
            Level::InTheSound(why) if why.contains("a player too")
        ));
        assert_eq!(level_from(&file(&[AIRPODS])), Level::OnTheDevice);
    }

    #[test]
    fn a_device_too_old_or_with_no_volume_is_left_alone() {
        let old = AIRPODS.replace("19110E090105", "19110E090103");
        let not_an_amplifier = AIRPODS.replace("090311090002", "090311090000");
        for text in [
            file(&[&old]),
            file(&[&not_an_amplifier]),
            file(&[JBL_CONTROLLER]),
            file(&[]),
            String::new(),
        ] {
            assert!(matches!(level_from(&text), Level::InTheSound(_)), "{text}");
        }
    }

    #[test]
    fn a_broken_record_is_no_record() {
        let whole = bytes(AIRPODS).unwrap();
        for length in 0..whole.len() {
            assert_eq!(target(&whole[..length]), None, "cut at {length}");
        }
        for at in 0..whole.len() {
            for value in [0x00, 0x35, 0x36, 0x37, 0xff] {
                let mut broken = whole.clone();
                broken[at] = value;
                // Whatever it makes of it, it comes back.
                let _ = target(&broken);
            }
        }
        assert_eq!(bytes("0g"), None);
    }
}
