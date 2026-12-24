//! The radio code against a scripted stand-in for the bus and BlueZ.
//!
//! The stand-in speaks real D-Bus over a socket pair: the handshake, then
//! the calls BlueZ would answer, with a small model of an adapter and the
//! devices near it. What it cannot show is that the real BlueZ agrees; that
//! is `dacos bt` on the player.

use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dacos_audio::{Goes, Output, Request, Routed, Samples, Service, Volume};
use dacos_bt::services::Services;
use dacos_bt::wire::{CALL, Framer};
use dacos_bt::{BluezBluetooth, Bus, Config, Message, Value};
use dacos_ui_model::bluetooth::{Bluetooth, Link, Power, State};

const ADAPTER: &str = "/org/bluez/hci0";

#[derive(Clone)]
struct Nearby {
    address: &'static str,
    name: Option<&'static str>,
    class: u32,
    paired: bool,
    connected: bool,
    trusted: bool,
    /// Known to BlueZ: remembered, or found by a search.
    known: bool,
    /// Pairing and connecting work.
    answers: bool,
    /// Connected, it takes no sound, and what puts that right.
    silent: Silent,
}

#[derive(Clone, Copy, PartialEq)]
enum Silent {
    No,
    /// Until its sound is asked for.
    UntilAsked,
    /// Until it is disconnected; BlueZ says that asking did work.
    UntilAfresh,
    /// The same, and asking for its sound is an error.
    UntilAfreshAndSaysSo,
    ForGood,
}

impl Nearby {
    fn path(&self) -> String {
        format!("{ADAPTER}/dev_{}", self.address.replace(':', "_"))
    }
}

#[derive(Default)]
struct Model {
    powered: bool,
    discovering: bool,
    devices: Vec<Nearby>,
    /// Every call made, as "Member path" (and the value, for a property).
    calls: Vec<String>,
    /// The daemon goes away.
    gone: bool,
    /// The daemon is there and takes calls, but answers none of them.
    silent: bool,
    /// The bus is there and BlueZ is not on it.
    absent: bool,
    /// How many times it will still refuse to switch the radio.
    refuses: u32,
}

fn headphones(address: &'static str, name: &'static str) -> Nearby {
    Nearby {
        address,
        name: Some(name),
        class: 0x24_0404,
        paired: false,
        connected: false,
        trusted: false,
        known: false,
        answers: true,
        silent: Silent::No,
    }
}

/// A remembered speaker, new headphones, headphones that are switched off
/// by the time they are chosen, a phone, and something with no name.
fn neighbourhood() -> Vec<Nearby> {
    vec![
        Nearby {
            paired: true,
            trusted: true,
            known: true,
            ..headphones("AA:00:00:00:00:01", "Kitchen Speaker")
        },
        headphones("AA:00:00:00:00:02", "Studio Headphones"),
        Nearby {
            answers: false,
            ..headphones("AA:00:00:00:00:03", "Old Earbuds")
        },
        Nearby {
            class: 0x5a_020c,
            ..headphones("AA:00:00:00:00:04", "Somebody's Phone")
        },
        Nearby {
            name: None,
            ..headphones("AA:00:00:00:00:05", "")
        },
    ]
}

fn objects(model: &Model) -> Value {
    let object = |path: String, interface: &str, properties: Value| {
        Value::Entry(
            Box::new(Value::Path(path)),
            Box::new(Value::Array(
                "{sa{sv}}".into(),
                vec![Value::Entry(
                    Box::new(Value::Str(interface.into())),
                    Box::new(properties),
                )],
            )),
        )
    };
    let mut all = vec![object(
        ADAPTER.into(),
        "org.bluez.Adapter1",
        Value::properties(vec![
            ("Alias", Value::Str("TempoTec V1".into())),
            ("Powered", Value::Bool(model.powered)),
            ("Discovering", Value::Bool(model.discovering)),
        ]),
    )];
    for device in model.devices.iter().filter(|d| d.known) {
        let dashed = device.address.replace(':', "-");
        let mut properties = vec![
            ("Address", Value::Str(device.address.into())),
            ("Alias", Value::Str(device.name.unwrap_or(&dashed).into())),
            ("Paired", Value::Bool(device.paired)),
            ("Trusted", Value::Bool(device.trusted)),
            ("Connected", Value::Bool(device.connected)),
            ("Class", Value::U32(device.class)),
            ("UUIDs", Value::Array("s".into(), vec![])),
        ];
        if let Some(name) = device.name {
            properties.push(("Name", Value::Str(name.into())));
        }
        all.push(object(
            device.path(),
            "org.bluez.Device1",
            Value::properties(properties),
        ));
    }
    Value::Array("{oa{sa{sv}}}".into(), all)
}

/// Answers one call; `None` for an answer that comes later (see `later`).
fn answer(model: &mut Model, call: &Message) -> Option<Message> {
    let path = call.path.clone().unwrap_or_default();
    let member = call.member.clone().unwrap_or_default();
    let ok = Some(Message::reply(call));
    let device = model.devices.iter().position(|d| d.path() == path);
    if member != "GetManagedObjects" && member != "Hello" {
        let value = match call.body.get(2).and_then(Value::as_bool) {
            Some(value) => format!(" {} {value}", call.body[1].as_str().unwrap_or("")),
            None => String::new(),
        };
        model.calls.push(format!("{member} {path}{value}"));
    }
    match member.as_str() {
        "Hello" => Some(Message::reply(call).arg(Value::Str(":1.9".into()))),
        "GetManagedObjects" => Some(Message::reply(call).arg(objects(model))),
        "Set" => {
            let name = call.body[1].as_str().unwrap();
            let value = call.body[2].as_bool().unwrap();
            match (name, device) {
                ("Powered", None) if model.refuses > 0 => {
                    model.refuses -= 1;
                    return Some(Message::error_reply(call, "org.bluez.Error.Busy", ""));
                }
                ("Powered", None) => {
                    model.powered = value;
                    if !value {
                        model.discovering = false;
                        for device in &mut model.devices {
                            device.connected = false;
                        }
                    }
                }
                ("Trusted", Some(device)) => model.devices[device].trusted = value,
                _ => {
                    return Some(Message::error_reply(
                        call,
                        "org.bluez.Error.InvalidArguments",
                        "",
                    ));
                }
            }
            ok
        }
        "SetDiscoveryFilter" => ok,
        "StartDiscovery" if !model.powered => Some(Message::error_reply(
            call,
            "org.bluez.Error.NotReady",
            "Resource Not Ready",
        )),
        "StartDiscovery" => {
            model.discovering = true;
            for device in &mut model.devices {
                device.known = true;
            }
            ok
        }
        "StopDiscovery" => {
            model.discovering = false;
            ok
        }
        "Disconnect" => {
            let device = &mut model.devices[device?];
            device.connected = false;
            if device.silent != Silent::ForGood {
                device.silent = Silent::No;
            }
            ok
        }
        "ConnectProfile" => {
            let device = &mut model.devices[device?];
            assert_eq!(
                call.body.first().and_then(Value::as_str),
                Some("0000110b-0000-1000-8000-00805f9b34fb")
            );
            match device.silent {
                Silent::UntilAsked => device.silent = Silent::No,
                Silent::UntilAfreshAndSaysSo => {
                    return Some(Message::error_reply(
                        call,
                        "org.bluez.Error.NotAvailable",
                        "Operation currently not available",
                    ));
                }
                _ => {}
            }
            ok
        }
        "RemoveDevice" => {
            let gone = call.body.first().and_then(Value::as_str).unwrap_or("");
            model.calls.push(format!("RemoveDevice of {gone}"));
            match model
                .devices
                .iter_mut()
                .find(|d| d.path() == gone && d.known)
            {
                Some(device) => {
                    device.known = false;
                    device.paired = false;
                    device.trusted = false;
                    device.connected = false;
                    ok
                }
                None => Some(Message::error_reply(
                    call,
                    "org.bluez.Error.DoesNotExist",
                    "Does Not Exist",
                )),
            }
        }
        // These take a moment, as the real ones do.
        "Pair" | "Connect" => None,
        _ => Some(Message::error_reply(
            call,
            "org.freedesktop.DBus.Error.UnknownMethod",
            "no such method",
        )),
    }
}

/// The answer to a `Pair` or `Connect` whose moment has passed.
fn later(model: &mut Model, call: &Message) -> Message {
    let path = call.path.clone().unwrap_or_default();
    let device = model.devices.iter_mut().find(|d| d.path() == path).unwrap();
    if !device.answers {
        return match call.member.as_deref() {
            Some("Pair") => Message::error_reply(
                call,
                "org.bluez.Error.ConnectionAttemptFailed",
                "Page Timeout",
            ),
            _ => Message::error_reply(call, "org.bluez.Error.Failed", "Host is down"),
        };
    }
    match call.member.as_deref() {
        Some("Pair") => device.paired = true,
        _ => device.connected = true,
    }
    Message::reply(call)
}

/// Runs the stand-in on one end of a socket pair and hands back the other.
fn daemon(model: Arc<Mutex<Model>>) -> UnixStream {
    let (ours, theirs) = UnixStream::pair().unwrap();
    std::thread::spawn(move || serve(theirs, model));
    ours
}

fn serve(mut stream: UnixStream, model: Arc<Mutex<Model>>) {
    // The handshake, in lines of text.
    let mut line = Vec::new();
    let mut byte = [0u8];
    loop {
        if stream.read(&mut byte).unwrap_or(0) == 0 {
            return;
        }
        line.push(byte[0]);
        if line.ends_with(b"\r\n") {
            if line.ends_with(b"BEGIN\r\n") {
                break;
            }
            if line.starts_with(b"NEGOTIATE_UNIX_FD") {
                stream.write_all(b"AGREE_UNIX_FD\r\n").unwrap();
            } else {
                assert!(line.starts_with(b"\0AUTH EXTERNAL "), "{line:?}");
                stream
                    .write_all(b"OK 0123456789abcdef0123456789abcdef\r\n")
                    .unwrap();
            }
            line.clear();
        }
    }
    stream
        .set_read_timeout(Some(Duration::from_millis(5)))
        .unwrap();
    let mut framer = Framer::default();
    let mut waiting: Vec<(Instant, Message)> = Vec::new();
    let mut serial = 0;
    let mut chunk = [0u8; 4096];
    loop {
        if model.lock().unwrap().gone {
            return;
        }
        match stream.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => framer.push(&chunk[..n]),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => return,
        }
        let mut out = Vec::new();
        while let Some(mut call) = framer.pop().unwrap() {
            assert_eq!(call.kind, CALL);
            // The bus stamps who sent it.
            call.sender = Some(":1.9".into());
            if model.lock().unwrap().silent {
                continue;
            }
            if call.member.as_deref() == Some("Disconnect") {
                // It ends what is under way, too.
                let (ended, rest): (Vec<_>, Vec<_>) =
                    waiting.into_iter().partition(|(_, w)| w.path == call.path);
                waiting = rest;
                for (_, call) in ended {
                    let error = "org.bluez.Error.Failed";
                    out.push(Message::error_reply(&call, error, "Cancelled"));
                }
            }
            if model.lock().unwrap().absent {
                let name = "org.freedesktop.DBus.Error.ServiceUnknown";
                out.push(Message::error_reply(&call, name, "no org.bluez"));
                continue;
            }
            match answer(&mut model.lock().unwrap(), &call) {
                Some(reply) => out.push(reply),
                None => waiting.push((Instant::now() + Duration::from_millis(120), call)),
            }
        }
        let now = Instant::now();
        let (due, rest): (Vec<_>, Vec<_>) = waiting.into_iter().partition(|(at, _)| *at <= now);
        waiting = rest;
        for (_, call) in due {
            out.push(later(&mut model.lock().unwrap(), &call));
        }
        for mut reply in out {
            serial += 1;
            reply.serial = serial;
            reply.sender = Some(":1.2".into());
            if stream.write_all(&reply.encode()).is_err() {
                return;
            }
        }
    }
}

fn config() -> Config {
    Config {
        poll_on: Duration::from_millis(20),
        poll_off: Duration::from_millis(40),
        scan: Duration::from_millis(400),
        attempt: Duration::from_secs(3),
        settle: Duration::from_millis(300),
        ..Config::default()
    }
}

fn radio(model: &Arc<Mutex<Model>>, config: Config) -> BluezBluetooth {
    let bus = Bus::over(daemon(model.clone())).unwrap();
    BluezBluetooth::over(bus, config).unwrap()
}

/// Ticks until the state is as wanted, for up to five seconds.
#[track_caller]
fn until(radio: &mut BluezBluetooth, what: &str, wanted: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        radio.tick(16);
        if wanted(radio.state()) {
            return;
        }
        if Instant::now() > deadline {
            panic!("never happened: {what}; the state is {:#?}", radio.state());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn link(state: &State, name: &str) -> Option<Link> {
    state
        .devices
        .iter()
        .find(|d| d.name == name)
        .map(|d| d.link)
}

fn calls(model: &Arc<Mutex<Model>>) -> Vec<String> {
    model.lock().unwrap().calls.clone()
}

fn position(calls: &[String], call: &str) -> usize {
    calls
        .iter()
        .position(|c| c == call)
        .unwrap_or_else(|| panic!("{call} was never made; the calls were {calls:#?}"))
}

const SPEAKER: &str = "/org/bluez/hci0/dev_AA_00_00_00_00_01";
const STUDIO: &str = "/org/bluez/hci0/dev_AA_00_00_00_00_02";

#[test]
fn the_radio_comes_on_searches_for_a_while_and_lists_what_plays_sound() {
    let model = Arc::new(Mutex::new(Model {
        devices: neighbourhood(),
        ..Model::default()
    }));
    let mut radio = radio(&model, config());
    assert_eq!(radio.state().power, Power::Off);
    assert!(radio.state().devices.is_empty());

    radio.set_power(true);
    until(&mut radio, "on and searching", |s| {
        s.power == Power::On && s.scanning
    });
    until(&mut radio, "three devices", |s| s.devices.len() == 3);
    let names: Vec<&str> = radio
        .state()
        .devices
        .iter()
        .map(|d| d.name.as_str())
        .collect();
    assert_eq!(
        names,
        ["Kitchen Speaker", "Studio Headphones", "Old Earbuds"],
        "the remembered one first; no phone, nothing without a name"
    );
    assert_eq!(link(radio.state(), "Kitchen Speaker"), Some(Link::Paired));
    assert_eq!(link(radio.state(), "Studio Headphones"), Some(Link::New));
    assert_eq!(radio.state().devices[1].id, "AA:00:00:00:00:02");

    // The search is stopped by itself.
    until(&mut radio, "the search over", |s| !s.scanning);
    assert_eq!(
        radio.state().devices.len(),
        3,
        "what was found stays listed"
    );
    let calls = calls(&model);
    let powered = position(&calls, "Set /org/bluez/hci0 Powered true");
    let filter = position(&calls, "SetDiscoveryFilter /org/bluez/hci0");
    let start = position(&calls, "StartDiscovery /org/bluez/hci0");
    let stop = position(&calls, "StopDiscovery /org/bluez/hci0");
    assert!(
        powered < filter && filter < start && start < stop,
        "{calls:#?}"
    );

    // Off: nothing is listed, and BlueZ was told.
    radio.set_power(false);
    until(&mut radio, "off", |s| s.power == Power::Off);
    assert!(radio.state().devices.is_empty());
    until(&mut radio, "BlueZ told", |_| !model.lock().unwrap().powered);
}

/// How often BlueZ was asked to switch the radio on or off.
fn switched(model: &Arc<Mutex<Model>>) -> usize {
    let is_power = |c: &&String| c.contains(" Powered ");
    calls(model).iter().filter(is_power).count()
}

#[test]
fn the_switch_answers_at_once_and_only_the_last_of_many_taps_counts() {
    let model = Arc::new(Mutex::new(Model {
        devices: neighbourhood(),
        ..Model::default()
    }));
    let mut radio = radio(&model, config());
    // BlueZ cannot answer while this is held, as when it is slow.
    let busy = model.lock().unwrap();
    radio.set_power(true);
    assert_eq!(radio.state().power, Power::TurningOn);
    // The first is under way by now; the others wait.
    std::thread::sleep(Duration::from_millis(50));
    for on in [false, true, false, true, false] {
        radio.set_power(on);
        assert_eq!(radio.state().power.is_on(), on);
        radio.tick(16);
        assert_eq!(radio.state().power.is_on(), on);
    }
    drop(busy);
    // It never shows anything but what was asked for last.
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(300) {
        radio.tick(16);
        assert_eq!(radio.state().power, Power::Off);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!model.lock().unwrap().powered);
    assert_eq!(switched(&model), 2, "on, and off");
}

#[test]
fn a_radio_that_refuses_is_asked_again_and_the_switch_goes_back_if_it_must() {
    let model = Arc::new(Mutex::new(Model {
        devices: neighbourhood(),
        refuses: 2,
        ..Model::default()
    }));
    let mut radio = radio(&model, config());
    radio.set_power(true);
    until(&mut radio, "on", |s| {
        assert!(s.power.is_on());
        s.power == Power::On
    });
    assert_eq!(switched(&model), 3);

    // Off as well.
    model.lock().unwrap().refuses = 2;
    radio.set_power(false);
    until(&mut radio, "off", |s| {
        assert_eq!(s.power, Power::Off);
        !model.lock().unwrap().powered
    });

    // For good: the switch goes back, and works again later.
    model.lock().unwrap().refuses = u32::MAX;
    radio.set_power(true);
    assert!(radio.state().power.is_on());
    until(&mut radio, "the switch going back", |s| {
        s.power == Power::Off
    });
    model.lock().unwrap().refuses = 0;
    radio.set_power(true);
    until(&mut radio, "on at last", |s| s.power == Power::On);
}

#[test]
fn remembered_devices_are_known_with_the_radio_off_and_one_can_be_forgotten() {
    use dacos_ui_model::bluetooth::Kind;
    let mut devices = neighbourhood();
    // The studio headphones are remembered too, and say what they are.
    devices[1].paired = true;
    devices[1].known = true;
    devices[1].class = 0x24_0418;
    let model = Arc::new(Mutex::new(Model {
        devices,
        ..Model::default()
    }));
    let mut radio = radio(&model, config());
    let known = |state: &State| -> Vec<(String, Link)> {
        state
            .known
            .iter()
            .map(|d| (d.name.clone(), d.link))
            .collect()
    };

    // Off: nothing to connect to, and both are known.
    assert_eq!(radio.state().power, Power::Off);
    assert!(radio.state().devices.is_empty());
    assert_eq!(
        known(radio.state()),
        [
            ("Kitchen Speaker".to_string(), Link::Paired),
            ("Studio Headphones".to_string(), Link::Paired)
        ]
    );
    assert_eq!(radio.state().known[1].kind, Kind::Headphones);
    assert_eq!(radio.state().known[1].id, "AA:00:00:00:00:02");

    // One is forgotten without the radio being turned on for it.
    radio.forget("AA:00:00:00:00:01");
    until(&mut radio, "the speaker forgotten", |s| s.known.len() == 1);
    assert_eq!(radio.state().known[0].name, "Studio Headphones");
    assert!(!model.lock().unwrap().powered);
    assert!(calls(&model).contains(&format!("RemoveDevice of {SPEAKER}")));

    // The other is connected to; what is known says so.
    radio.set_power(true);
    until(&mut radio, "on", |s| s.power == Power::On);
    radio.connect("AA:00:00:00:00:02");
    until(&mut radio, "connected", |s| s.connected().is_some());
    assert_eq!(known(radio.state())[0].1, Link::Connected);

    // Forgetting the connected one lets it go and takes it off both lists
    // (the search has been stopped for the connecting, so it is not found
    // again).
    radio.forget("AA:00:00:00:00:02");
    until(&mut radio, "the headphones forgotten", |s| {
        s.known.is_empty()
    });
    assert!(radio.state().connected().is_none());
    assert_eq!(link(radio.state(), "Studio Headphones"), None);
    {
        let model = model.lock().unwrap();
        assert!(!model.devices[1].paired && !model.devices[1].connected);
    }

    // Something BlueZ does not have is nothing to forget.
    let before = calls(&model).len();
    radio.forget("AA:00:00:00:00:99");
    radio.tick(16);
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(calls(&model).len(), before, "no call was made for it");

    // A search started again finds them, as devices never connected to.
    until(&mut radio, "not searching", |s| !s.scanning);
    radio.search();
    until(&mut radio, "searching again", |s| s.scanning);
    until(&mut radio, "found again", |s| {
        link(s, "Studio Headphones") == Some(Link::New)
            && link(s, "Kitchen Speaker") == Some(Link::New)
    });
    assert!(radio.state().known.is_empty());
    until(&mut radio, "the second search over", |s| !s.scanning);
}

#[test]
fn a_new_device_is_paired_trusted_and_connected_and_only_one_at_a_time() {
    let model = Arc::new(Mutex::new(Model {
        devices: neighbourhood(),
        ..Model::default()
    }));
    let mut radio = radio(&model, config());
    radio.set_power(true);
    until(&mut radio, "three devices", |s| s.devices.len() == 3);

    // New headphones: the search stops, then pair, trust, connect.
    radio.connect("AA:00:00:00:00:02");
    until(&mut radio, "connecting", |s| {
        link(s, "Studio Headphones") == Some(Link::Connecting)
    });
    until(&mut radio, "connected", |s| {
        link(s, "Studio Headphones") == Some(Link::Connected)
    });
    assert_eq!(
        radio.state().devices[0].name,
        "Kitchen Speaker",
        "the list keeps its order"
    );
    assert_eq!(radio.state().connected().unwrap().name, "Studio Headphones");
    let made = calls(&model);
    let stop = position(&made, "StopDiscovery /org/bluez/hci0");
    let pair = position(&made, &format!("Pair {STUDIO}"));
    let trust = position(&made, &format!("Set {STUDIO} Trusted true"));
    let connect = position(&made, &format!("Connect {STUDIO}"));
    assert!(stop < pair && pair < trust && trust < connect, "{made:#?}");

    // The remembered speaker: no pairing, and the headphones are let go.
    radio.connect("AA:00:00:00:00:01");
    until(&mut radio, "the speaker connected", |s| {
        link(s, "Kitchen Speaker") == Some(Link::Connected)
    });
    assert_eq!(
        link(radio.state(), "Studio Headphones"),
        Some(Link::Paired),
        "sound goes to one place, and the headphones are remembered now"
    );
    let made = calls(&model);
    assert!(!made.contains(&format!("Pair {SPEAKER}")), "{made:#?}");
    assert!(
        position(&made, &format!("Disconnect {STUDIO}"))
            < position(&made, &format!("Connect {SPEAKER}"))
    );

    // Let go of.
    radio.disconnect("AA:00:00:00:00:01");
    until(&mut radio, "disconnected", |s| {
        link(s, "Kitchen Speaker") == Some(Link::Paired)
    });
    assert!(radio.state().connected().is_none());

    // An address that is not in the list does nothing.
    let before = calls(&model).len();
    radio.connect("AA:00:00:00:00:99");
    radio.connect("AA:00:00:00:00:04");
    std::thread::sleep(Duration::from_millis(100));
    radio.tick(16);
    let after: Vec<String> = calls(&model)[before..].to_vec();
    assert!(
        !after.iter().any(|c| c.contains("99")),
        "nothing was asked about a device BlueZ does not have: {after:#?}"
    );
}

#[test]
fn whoever_routes_the_sound_is_told_while_a_device_is_connected() {
    let model = Arc::new(Mutex::new(Model {
        devices: neighbourhood(),
        ..Model::default()
    }));
    let config = config();
    let sound = config.sound.clone();
    let mut radio = radio(&model, config);
    radio.set_power(true);
    until(&mut radio, "three devices", |s| s.devices.len() == 3);
    assert_eq!(sound.get(), Goes::Main, "nothing is connected yet");

    radio.connect("AA:00:00:00:00:01");
    until(&mut radio, "connected", |s| s.connected().is_some());
    assert_eq!(sound.get(), Goes::Other);

    radio.disconnect("AA:00:00:00:00:01");
    until(&mut radio, "disconnected", |s| s.connected().is_none());
    assert_eq!(sound.get(), Goes::Main);

    // And not left set when the radio code goes.
    radio.connect("AA:00:00:00:00:01");
    until(&mut radio, "connected again", |s| s.connected().is_some());
    drop(radio);
    assert_eq!(sound.get(), Goes::Main);
}

/// Everything the switch says from now on, each thing once, for as long as
/// `going` holds.
fn said(sound: &dacos_audio::Switch, mut going: impl FnMut() -> bool) -> Vec<Goes> {
    let mut said = vec![sound.get()];
    loop {
        let on = going();
        let now = sound.get();
        if said.last() != Some(&now) {
            said.push(now);
        }
        if !on {
            return said;
        }
        std::thread::sleep(Duration::from_micros(200));
    }
}

#[test]
fn whoever_routes_the_sound_is_told_that_it_moves_from_one_device_to_another() {
    let model = Arc::new(Mutex::new(Model {
        devices: neighbourhood(),
        ..Model::default()
    }));
    let config = config();
    let sound = config.sound.clone();
    let mut radio = radio(&model, config);
    radio.set_power(true);
    until(&mut radio, "three devices", |s| s.devices.len() == 3);
    let to = |radio: &mut BluezBluetooth, address: &str, name: &str, link_then: Link| {
        // Connecting may be under way before the first look.
        let before = sound.get();
        radio.connect(address);
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut all = said(&sound, || {
            radio.tick(16);
            assert!(Instant::now() < deadline, "{name} was never {link_then:?}");
            link(radio.state(), name) != Some(link_then) || sound.get() == Goes::Moving
        });
        if all.first() != Some(&before) {
            all.insert(0, before);
        }
        all
    };

    // The first device: there is nothing to move from.
    assert_eq!(
        to(
            &mut radio,
            "AA:00:00:00:00:01",
            "Kitchen Speaker",
            Link::Connected
        ),
        [Goes::Main, Goes::Other]
    );
    // Another, which is paired with first: never "nowhere" on the way.
    assert_eq!(
        to(
            &mut radio,
            "AA:00:00:00:00:02",
            "Studio Headphones",
            Link::Connected
        ),
        [Goes::Other, Goes::Moving, Goes::Other]
    );
    // One that is not there: the sound has nowhere to go after it.
    assert_eq!(
        to(&mut radio, "AA:00:00:00:00:03", "Old Earbuds", Link::Failed),
        [Goes::Other, Goes::Moving, Goes::Main]
    );
    // One that BlueZ says cannot be connected to, and that is a moment
    // later all the same.
    radio.connect("AA:00:00:00:00:01");
    until(&mut radio, "connected", |s| s.connected().is_some());
    radio.connect("AA:00:00:00:00:03");
    until(&mut radio, "trying", |s| {
        link(s, "Old Earbuds") == Some(Link::Connecting)
    });
    until(&mut radio, "a no", |s| {
        link(s, "Old Earbuds") == Some(Link::Failed)
    });
    assert_eq!(sound.get(), Goes::Moving, "it is waited for a little");
    model.lock().unwrap().devices[2].connected = true;
    let mut then = said(&sound, || sound.get() == Goes::Moving);
    assert_eq!(then.pop(), Some(Goes::Other));
    // Given up on the way.
    radio.connect("AA:00:00:00:00:01");
    until(&mut radio, "connected", |s| s.connected().is_some());
    radio.connect("AA:00:00:00:00:02");
    until(&mut radio, "on the way", |_| sound.get() == Goes::Moving);
    radio.disconnect("AA:00:00:00:00:02");
    until(&mut radio, "given up", |_| sound.get() == Goes::Main);
}

#[test]
fn a_third_device_chosen_while_the_second_connects_is_the_only_one_to_get_there() {
    let mut devices = neighbourhood();
    devices[2].answers = true;
    for device in &mut devices[..3] {
        device.paired = true;
        device.known = true;
    }
    let model = Arc::new(Mutex::new(Model {
        devices,
        ..Model::default()
    }));
    let config = config();
    let sound = config.sound.clone();
    let mut radio = radio(&model, config);
    radio.set_power(true);
    until(&mut radio, "three devices", |s| s.devices.len() == 3);
    radio.connect("AA:00:00:00:00:01");
    until(&mut radio, "connected", |s| s.connected().is_some());
    radio.connect("AA:00:00:00:00:02");
    radio.connect("AA:00:00:00:00:03");
    let made = |call: String| calls(&model).contains(&call);
    until(&mut radio, "the third connected", |s| {
        link(s, "Old Earbuds") == Some(Link::Connected)
    });
    assert!(made(format!("Connect {STUDIO}")));
    assert!(
        made(format!("Disconnect {STUDIO}")),
        "the second is not left to connect as well: {:#?}",
        calls(&model)
    );
    until(&mut radio, "the sound is there", |_| {
        sound.get() == Goes::Other
    });
}

/// Where the music went: which output or device, and how many samples.
type Heard = Arc<Mutex<Vec<(String, usize)>>>;

fn hears(heard: &Heard, who: &str, samples: usize) {
    let mut heard = heard.lock().unwrap();
    match heard.last_mut() {
        Some((last, count)) if last == who => *count += samples,
        _ => heard.push((who.to_owned(), samples)),
    }
}

/// The headphone socket.
struct Socket(Heard);

impl Output for Socket {
    fn start(&mut self, _: u32, _: u16, _: bool) -> Result<(), String> {
        Ok(())
    }
    fn write(&mut self, samples: Samples<'_>) -> Result<(), String> {
        std::thread::sleep(Duration::from_millis(2));
        hears(&self.0, "socket", samples.len());
        Ok(())
    }
    fn set_attenuation(&mut self, _: u8) -> Result<(), String> {
        Ok(())
    }
    fn pause(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn resume(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn finish(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// What BlueALSA does: sound for the device that is connected, and an error
/// as soon as it is not.
struct Air {
    model: Arc<Mutex<Model>>,
    to: Option<&'static str>,
    heard: Heard,
}

impl Output for Air {
    fn start(&mut self, _: u32, _: u16, _: bool) -> Result<(), String> {
        if self.to.is_none() {
            let model = self.model.lock().unwrap();
            let mut devices = model.devices.iter();
            let takes = devices.find(|d| d.connected && d.silent == Silent::No);
            self.to = Some(takes.ok_or("no Bluetooth device is taking sound")?.address);
        }
        Ok(())
    }
    fn write(&mut self, samples: Samples<'_>) -> Result<(), String> {
        std::thread::sleep(Duration::from_millis(2));
        let to = self.to.ok_or("not started")?;
        let model = self.model.lock().unwrap();
        let mut devices = model.devices.iter();
        if !devices.any(|d| d.address == to && d.connected && d.silent == Silent::No) {
            self.to = None;
            return Err("the Bluetooth device is gone".into());
        }
        drop(model);
        hears(&self.heard, to, samples.len());
        Ok(())
    }
    fn set_attenuation(&mut self, _: u8) -> Result<(), String> {
        Ok(())
    }
    fn pause(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn resume(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn finish(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn release(&mut self) {
        self.to = None;
    }
}

/// A minute of silence as a WAV file, 8,000 samples a second.
fn a_song() -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!(
        "dacos-moving-{}-{:?}.wav",
        std::process::id(),
        std::thread::current().id()
    ));
    let bytes = 60 * 8_000 * 2u32;
    let mut file: Vec<u8> = Vec::new();
    file.extend(b"RIFF");
    file.extend((36 + bytes).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    file.extend(1u16.to_le_bytes());
    file.extend(1u16.to_le_bytes());
    file.extend(8_000u32.to_le_bytes());
    file.extend(16_000u32.to_le_bytes());
    file.extend(2u16.to_le_bytes());
    file.extend(16u16.to_le_bytes());
    file.extend(b"data");
    file.extend(bytes.to_le_bytes());
    file.resize(file.len() + bytes as usize, 0);
    std::fs::write(&path, file).unwrap();
    path
}

/// Plays a song with a device connected that takes no sound, as the owner's
/// AirPods did on the player after a pause of fourteen minutes.
fn silent(how: Silent) -> (Arc<Mutex<Model>>, BluezBluetooth, Service, Heard) {
    let model = Arc::new(Mutex::new(Model {
        devices: neighbourhood(),
        ..Model::default()
    }));
    let config = config();
    let sound = config.sound.clone();
    let mut radio = radio(&model, config);
    radio.set_power(true);
    until(&mut radio, "three devices", |s| s.devices.len() == 3);
    radio.connect("AA:00:00:00:00:01");
    until(&mut radio, "the speaker", |s| s.connected().is_some());
    model.lock().unwrap().devices[0].silent = how;

    let heard = Heard::default();
    let (for_output, air) = (heard.clone(), model.clone());
    let service = Service::spawn(
        move || {
            let routed = Routed::new(
                Box::new(Socket(for_output.clone())),
                Box::new(Air {
                    model: air.clone(),
                    to: None,
                    heard: for_output.clone(),
                }),
                sound.clone(),
            );
            let soon = Duration::from_millis(200);
            Ok(Box::new(routed.asking_after(soon)) as Box<dyn Output>)
        },
        Volume::new(40, 100),
    );
    service.send(Request::Play {
        queue: vec![a_song()],
        start: 0,
        up: 0,
    });
    (model, radio, service, heard)
}

#[test]
fn a_connected_device_that_takes_no_sound_has_its_sound_put_right() {
    for (how, asked, afresh) in [
        (Silent::UntilAsked, 1, 0),
        (Silent::UntilAfresh, 1, 1),
        (Silent::UntilAfreshAndSaysSo, 1, 1),
    ] {
        let (model, mut radio, service, heard) = silent(how);
        until(&mut radio, "music at the speaker", |_| {
            !heard.lock().unwrap().is_empty()
        });
        let status = service.status();
        assert!(status.playing && status.error.is_none(), "{status:?}");
        assert!(service.take_played().is_empty(), "it is still one playing");
        let heard = heard.lock().unwrap();
        assert_eq!(heard[0].0, "AA:00:00:00:00:01", "never the socket");
        let calls = calls(&model);
        let count = |call: &str| {
            let call = format!("{call} {SPEAKER}");
            calls.iter().filter(|c| **c == call).count()
        };
        assert_eq!(count("ConnectProfile"), asked);
        assert_eq!(count("Disconnect"), afresh);
        assert_eq!(count("Connect"), 1 + afresh);
    }
}

#[test]
fn a_device_that_cannot_be_brought_to_sound_is_let_go_and_the_song_keeps_its_place() {
    let (_model, mut radio, service, heard) = silent(Silent::ForGood);
    until(&mut radio, "paused", |_| {
        let status = service.status();
        status.loaded && !status.playing
    });
    assert!(service.status().error.is_some());
    assert!(heard.lock().unwrap().is_empty(), "nothing at the socket");
    assert!(service.take_played().is_empty(), "it has not failed");
    until(&mut radio, "shown as not connected", |s| {
        link(s, "Kitchen Speaker") == Some(Link::Failed)
    });
    // Play is pressed: the socket is where sound goes now.
    service.send(Request::Toggle);
    until(&mut radio, "music at the socket", |_| {
        heard.lock().unwrap().iter().any(|(who, _)| who == "socket")
    });
}

/// Bluetooth is switched off, or the headphones go into their case.
#[test]
fn a_song_is_paused_at_its_place_when_its_headphones_go_away() {
    let (model, mut radio, service, heard) = silent(Silent::No);
    until(&mut radio, "music", |_| !heard.lock().unwrap().is_empty());
    model.lock().unwrap().devices[0].connected = false;
    until(&mut radio, "paused", |_| {
        let status = service.status();
        status.loaded && !status.playing
    });
    assert!(service.take_played().is_empty(), "it has not ended");
    assert!(service.status().position_ms > 0);
    let heard = heard.lock().unwrap();
    assert!(heard.iter().all(|(who, _)| who != "socket"));
    let calls = calls(&model);
    assert!(
        !calls.iter().any(|c| c.starts_with("ConnectProfile")),
        "nor are they called back"
    );
}

/// The radio, the switch and the playback thread together: what the owner
/// does when they tap another device while a song plays.
#[test]
fn a_song_goes_on_when_another_device_is_chosen() {
    let model = Arc::new(Mutex::new(Model {
        devices: neighbourhood(),
        ..Model::default()
    }));
    let config = config();
    let sound = config.sound.clone();
    let mut radio = radio(&model, config);
    radio.set_power(true);
    until(&mut radio, "three devices", |s| s.devices.len() == 3);
    radio.connect("AA:00:00:00:00:01");
    until(&mut radio, "the speaker", |s| s.connected().is_some());

    let heard = Heard::default();
    let (for_output, air) = (heard.clone(), model.clone());
    let service = Service::spawn(
        move || {
            Ok(Box::new(Routed::new(
                Box::new(Socket(for_output.clone())),
                Box::new(Air {
                    model: air.clone(),
                    to: None,
                    heard: for_output.clone(),
                }),
                sound.clone(),
            )) as Box<dyn Output>)
        },
        Volume::new(40, 100),
    );
    service.send(Request::Play {
        queue: vec![a_song()],
        start: 0,
        up: 0,
    });
    let goes_to = |who: &str| {
        let heard = heard.lock().unwrap();
        heard.last().is_some_and(|(last, _)| last == who)
    };
    until(&mut radio, "music at the speaker", |_| {
        goes_to("AA:00:00:00:00:01")
    });

    // Another device is tapped.
    radio.connect("AA:00:00:00:00:02");
    until(&mut radio, "music at the headphones", |_| {
        goes_to("AA:00:00:00:00:02")
    });
    let status = service.status();
    assert!(status.playing && status.error.is_none(), "{status:?}");
    assert!(service.take_played().is_empty(), "it is still one playing");
    let whole: usize = heard.lock().unwrap().iter().map(|(_, n)| n).sum();
    let place = status.position_ms as usize * 8;
    assert!(
        place.abs_diff(whole) < 8_000,
        "it went on at its place: {place} against {whole}"
    );

    // And one that is not there: the song waits at its place, paused.
    radio.connect("AA:00:00:00:00:03");
    until(&mut radio, "paused", |_| !service.status().playing);
    let status = service.status();
    assert!(status.loaded && status.error.is_some(), "{status:?}");
    assert!(service.take_played().is_empty(), "it has not failed");
    assert!(!goes_to("socket"), "nothing came out of the player itself");
    // Play is pressed: then it does.
    service.send(Request::Toggle);
    until(&mut radio, "music at the socket", |_| goes_to("socket"));
    assert!(service.status().position_ms >= status.position_ms);
    assert!(service.status().error.is_none());
}

#[test]
fn a_device_that_does_not_answer_fails_and_can_be_tried_again() {
    let model = Arc::new(Mutex::new(Model {
        devices: neighbourhood(),
        ..Model::default()
    }));
    let mut radio = radio(&model, config());
    radio.set_power(true);
    until(&mut radio, "three devices", |s| s.devices.len() == 3);

    radio.connect("AA:00:00:00:00:03");
    until(&mut radio, "connecting", |s| {
        link(s, "Old Earbuds") == Some(Link::Connecting)
    });
    until(&mut radio, "failed", |s| {
        link(s, "Old Earbuds") == Some(Link::Failed)
    });
    assert!(radio.state().connected().is_none());

    // They are switched on, and it is tried again.
    model.lock().unwrap().devices[2].answers = true;
    radio.connect("AA:00:00:00:00:03");
    until(&mut radio, "connected", |s| {
        link(s, "Old Earbuds") == Some(Link::Connected)
    });

    // A device whose answer never comes fails when its time is up.
    let slow = Config {
        attempt: Duration::from_millis(60),
        ..config()
    };
    let model = Arc::new(Mutex::new(Model {
        devices: neighbourhood(),
        ..Model::default()
    }));
    let mut radio = self::radio(&model, slow);
    radio.set_power(true);
    until(&mut radio, "three devices", |s| s.devices.len() == 3);
    radio.connect("AA:00:00:00:00:02");
    until(&mut radio, "failed for lack of an answer", |s| {
        link(s, "Studio Headphones") == Some(Link::Failed)
    });
}

#[test]
fn the_radio_is_left_as_it_was_found() {
    // Found off, switched on by DACOS: off again when DACOS goes.
    let model = Arc::new(Mutex::new(Model {
        devices: neighbourhood(),
        ..Model::default()
    }));
    let mut radio = radio(&model, config());
    radio.set_power(true);
    until(&mut radio, "on", |s| s.power == Power::On);
    drop(radio);
    assert!(!model.lock().unwrap().powered);

    // Found on (the stock player had it on): left on, and what is
    // connected is shown from the start.
    let mut devices = neighbourhood();
    devices[0].connected = true;
    let model = Arc::new(Mutex::new(Model {
        powered: true,
        devices,
        ..Model::default()
    }));
    let mut radio = self::radio(&model, config());
    assert_eq!(radio.state().power, Power::On);
    assert_eq!(radio.state().connected().unwrap().name, "Kitchen Speaker");
    radio.tick(16);
    drop(radio);
    assert!(model.lock().unwrap().powered);
    assert!(
        calls(&model).is_empty(),
        "nothing was changed: {:?}",
        calls(&model)
    );
}

#[test]
fn no_bus_no_adapter_or_a_daemon_that_goes_away_is_no_bluetooth() {
    // No bus at all.
    let nowhere = Config {
        socket: "/nonexistent/dacos/system_bus_socket".into(),
        ..config()
    };
    assert!(BluezBluetooth::start(nowhere).is_err());

    // A bus, and BlueZ with another adapter or none.
    let model = Arc::new(Mutex::new(Model::default()));
    let bus = Bus::over(daemon(model.clone())).unwrap();
    assert_eq!(bus.name(), ":1.9");
    let elsewhere = Config {
        adapter: "/org/bluez/hci7".into(),
        ..config()
    };
    let Err(why) = BluezBluetooth::over(bus, elsewhere) else {
        panic!("an adapter that is not there was accepted");
    };
    assert!(why.to_string().contains("hci7"), "{why}");

    // The daemon goes away while the radio is on: the switch says so.
    let model = Arc::new(Mutex::new(Model {
        devices: neighbourhood(),
        ..Model::default()
    }));
    let mut radio = radio(&model, config());
    radio.set_power(true);
    until(&mut radio, "on", |s| s.power == Power::On);
    model.lock().unwrap().gone = true;
    until(&mut radio, "unavailable", |s| s.power == Power::Unavailable);
    assert!(radio.state().devices.is_empty());
    // Requests after that go nowhere and do not hang.
    radio.set_power(true);
    radio.connect("AA:00:00:00:00:01");
    radio.tick(16);
    assert_eq!(radio.state().power, Power::Unavailable);
}

#[test]
fn a_daemon_that_falls_silent_is_no_bluetooth_until_it_answers_again() {
    // Seen on the player 2026-12-19: BlueZ answered nothing for some
    // minutes and then went on as if nothing had happened.
    let model = Arc::new(Mutex::new(Model {
        devices: neighbourhood(),
        ..Model::default()
    }));
    let quick = Config {
        call: Duration::from_millis(60),
        ..config()
    };
    let mut radio = radio(&model, quick);
    radio.set_power(true);
    until(&mut radio, "three devices", |s| s.devices.len() == 3);

    model.lock().unwrap().silent = true;
    until(&mut radio, "unavailable", |s| s.power == Power::Unavailable);
    assert!(radio.state().devices.is_empty());
    // What is asked meanwhile is dropped, not kept for later.
    radio.connect("AA:00:00:00:00:02");
    std::thread::sleep(Duration::from_millis(100));

    model.lock().unwrap().silent = false;
    until(&mut radio, "on again", |s| {
        s.power == Power::On && s.devices.len() == 3
    });
    assert_eq!(link(radio.state(), "Studio Headphones"), Some(Link::New));
    assert!(
        !calls(&model).iter().any(|c| c.starts_with("Pair ")),
        "{:?}",
        calls(&model)
    );
    // And it works as before.
    radio.connect("AA:00:00:00:00:02");
    until(&mut radio, "connected", |s| {
        link(s, "Studio Headphones") == Some(Link::Connected)
    });
}

#[test]
fn the_bus_is_connected_to_again_after_it_goes() {
    // The stock system stops and starts the bus itself when the player
    // sleeps and wakes (`bt_suspend`, `bt_resume`).
    let socket = std::env::temp_dir().join(format!("dacos-bt-test-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).unwrap();
    let model = Arc::new(Mutex::new(Model {
        devices: neighbourhood(),
        ..Model::default()
    }));
    let served = model.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let model = served.clone();
            std::thread::spawn(move || serve(stream, model));
        }
    });
    let mut radio = BluezBluetooth::start(Config {
        socket: socket.clone(),
        ..config()
    })
    .unwrap();
    radio.set_power(true);
    until(&mut radio, "three devices", |s| s.devices.len() == 3);

    // Every connection is dropped, and new ones are dropped at once.
    model.lock().unwrap().gone = true;
    until(&mut radio, "unavailable", |s| s.power == Power::Unavailable);
    std::thread::sleep(Duration::from_millis(150));
    radio.tick(16);
    assert_eq!(radio.state().power, Power::Unavailable);

    // The bus is back, with the radio off as after a wake.
    {
        let mut model = model.lock().unwrap();
        model.gone = false;
        model.powered = false;
        model.discovering = false;
    }
    until(&mut radio, "off, and there", |s| s.power == Power::Off);
    radio.set_power(true);
    until(&mut radio, "three devices again", |s| s.devices.len() == 3);
    drop(radio);
    let _ = std::fs::remove_file(&socket);
}

#[test]
fn a_system_that_is_still_starting_is_waited_for_and_a_tap_is_not_lost() {
    let folder = std::env::temp_dir().join(format!("dacos-bt-ready-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let (socket, ready) = (folder.join("bus"), folder.join("ready"));
    let model = Arc::new(Mutex::new(Model {
        devices: neighbourhood(),
        ..Model::default()
    }));
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let serving = model.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let model = serving.clone();
            std::thread::spawn(move || serve(stream, model));
        }
    });
    let config = || Config {
        socket: socket.clone(),
        ..config()
    };

    // BlueZ answers already, but whoever started it is not done with it.
    let mut radio = BluezBluetooth::start_when_ready(config(), &ready);
    assert_eq!(radio.state().power, Power::Off);
    radio.set_power(true);
    assert!(radio.state().power.is_on(), "the switch answers");
    std::thread::sleep(Duration::from_millis(200));
    radio.tick(16);
    assert!(radio.state().power.is_on());
    assert!(calls(&model).is_empty(), "it is left alone");
    std::fs::write(&ready, "").unwrap();
    until(&mut radio, "the radio on", |s| s.power == Power::On);
    drop(radio);

    // It never says it is ready: the switch does, and what was asked for is
    // not done later on. What there is is taken all the same.
    std::fs::remove_file(&ready).unwrap();
    std::fs::remove_file(&socket).unwrap();
    let soon = Duration::from_millis(100);
    let mut radio = BluezBluetooth::start_when_ready_within(config(), &ready, soon);
    radio.set_power(true);
    until(&mut radio, "no radio", |s| s.power == Power::Unavailable);
    radio.set_power(true);
    assert_eq!(radio.state().power, Power::Unavailable);
    let before = switched(&model);
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let serving = model.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let model = serving.clone();
            std::thread::spawn(move || serve(stream, model));
        }
    });
    until(&mut radio, "the radio, off", |s| s.power == Power::Off);
    std::thread::sleep(Duration::from_millis(150));
    radio.tick(16);
    assert_eq!(radio.state().power, Power::Off);
    assert_eq!(switched(&model), before);
    let began = std::time::Instant::now();
    drop(radio);
    assert!(began.elapsed() < Duration::from_secs(2));
    let _ = std::fs::remove_dir_all(&folder);
}

/// Stops and starts the stand-in for BlueZ, and notes what it was told.
#[derive(Clone)]
struct Programs {
    model: Arc<Mutex<Model>>,
    told: Arc<Mutex<Vec<&'static str>>>,
    /// They cannot be stopped.
    stuck: bool,
    /// Started, they do not come.
    dead: bool,
}

impl std::fmt::Debug for Programs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Programs")
    }
}

impl Services for Programs {
    fn stop(&mut self) -> std::io::Result<()> {
        self.told.lock().unwrap().push("stop");
        if self.stuck {
            return Err(std::io::Error::other("one of them does not run"));
        }
        self.model.lock().unwrap().absent = true;
        Ok(())
    }

    fn start(&mut self) -> std::io::Result<()> {
        self.told.lock().unwrap().push("start");
        let model = self.model.clone();
        if !self.dead {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(150));
                model.lock().unwrap().absent = false;
            });
        }
        Ok(())
    }

    fn ready(&mut self) -> std::io::Result<()> {
        self.told.lock().unwrap().push("ready");
        Ok(())
    }

    fn leave(&mut self) {
        self.told.lock().unwrap().push("leave");
    }
}

impl Programs {
    fn of(model: &Arc<Mutex<Model>>) -> Programs {
        Programs {
            model: model.clone(),
            told: Arc::default(),
            stuck: false,
            dead: false,
        }
    }

    fn told(&self) -> Vec<&'static str> {
        self.told.lock().unwrap().clone()
    }

    fn config(&self) -> Config {
        Config {
            services: Some(Arc::new(Mutex::new(self.clone()))),
            rest_after: Duration::from_millis(200),
            wake: Duration::from_millis(600),
            ..config()
        }
    }

    fn until_told(&self, what: &str) {
        let began = Instant::now();
        while !self.told().contains(&what) {
            assert!(began.elapsed() < Duration::from_secs(5), "never: {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn near() -> Arc<Mutex<Model>> {
    Arc::new(Mutex::new(Model {
        devices: neighbourhood(),
        ..Model::default()
    }))
}

#[test]
fn bluez_is_stopped_while_the_radio_is_off_and_started_for_the_switch() {
    let model = near();
    let programs = Programs::of(&model);
    let mut radio = radio(&model, programs.config());
    radio.set_power(true);
    until(&mut radio, "the radio on", |s| s.power == Power::On);
    std::thread::sleep(Duration::from_millis(400));
    assert!(programs.told().is_empty(), "not while the radio is on");

    radio.set_power(false);
    until(&mut radio, "the radio off", |s| s.power == Power::Off);
    programs.until_told("stop");
    std::thread::sleep(Duration::from_millis(200));
    radio.tick(16);
    // Off, not "not available", and what is remembered is still known.
    assert_eq!(radio.state().power, Power::Off);
    assert_eq!(radio.state().known.len(), 1);
    assert_eq!(programs.told(), ["stop"], "once");

    radio.set_power(true);
    assert_eq!(radio.state().power, Power::TurningOn, "it answers at once");
    until(&mut radio, "the radio on again", |s| s.power == Power::On);
    assert_eq!(programs.told(), ["stop", "start", "ready"]);
}

#[test]
fn switched_off_again_while_bluez_starts_it_stays_off() {
    let model = near();
    let programs = Programs::of(&model);
    let mut radio = radio(&model, programs.config());
    programs.until_told("stop");
    radio.set_power(true);
    programs.until_told("start");
    radio.set_power(false);
    programs.until_told("ready");
    std::thread::sleep(Duration::from_millis(100));
    radio.tick(16);
    assert_eq!(radio.state().power, Power::Off);
    assert_eq!(switched(&model), 0, "the radio was never on");
}

#[test]
fn a_device_is_forgotten_though_bluez_is_stopped() {
    let model = near();
    let programs = Programs::of(&model);
    let mut radio = radio(&model, programs.config());
    programs.until_told("stop");
    radio.forget("AA:00:00:00:00:01");
    until(&mut radio, "gone from the list", |s| s.known.is_empty());
    programs.until_told("ready");
    let removed = || calls(&model).iter().any(|c| c.starts_with("RemoveDevice"));
    until(&mut radio, "gone from BlueZ", |_| removed());
    radio.tick(16);
    assert!(radio.state().known.is_empty());
    assert_eq!(radio.state().power, Power::Off);
}

#[test]
fn a_bluez_that_does_not_come_back_is_said_and_one_that_stays_is_left() {
    let model = near();
    let programs = Programs {
        dead: true,
        ..Programs::of(&model)
    };
    let mut dead = radio(&model, programs.config());
    programs.until_told("stop");
    dead.set_power(true);
    until(&mut dead, "no radio", |s| s.power == Power::Unavailable);
    assert_eq!(programs.told(), ["stop", "start", "leave"]);
    // Whenever it comes after all, it is taken.
    model.lock().unwrap().absent = false;
    until(&mut dead, "the radio, off", |s| s.power == Power::Off);

    let model = near();
    let stuck = Programs {
        stuck: true,
        ..Programs::of(&model)
    };
    let mut radio = radio(&model, stuck.config());
    stuck.until_told("stop");
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(stuck.told(), ["stop"], "it is not tried again");
    radio.set_power(true);
    until(&mut radio, "the radio on", |s| s.power == Power::On);
}

#[test]
fn whoever_comes_after_dacos_has_bluez_again() {
    let model = near();
    let programs = Programs::of(&model);
    let radio_ = radio(&model, programs.config());
    programs.until_told("stop");
    drop(radio_);
    assert_eq!(programs.told(), ["stop", "leave"]);
}
