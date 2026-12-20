//! Looking for a newer version, fetching and checking it, against a small
//! server on this computer that can be made to misbehave.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use dacos_net::update::{self, Release, Source, Trouble, Version, Why};
use dacos_net::updater::{Config, Updater};
use dacos_ui_model::updates::{self, News, Stage, Updates};
use ring::digest;
use ring::signature::{Ed25519KeyPair, KeyPair};

#[derive(Default)]
struct Shop {
    files: HashMap<String, Vec<u8>>,
    /// Hangs up after so many bytes of a program, once for each number.
    hang_up_after: Vec<usize>,
    /// Sends the whole of a file whatever was asked for.
    no_ranges: bool,
    /// What was asked for, with where from.
    asked: Vec<String>,
}

struct Server {
    shop: Arc<Mutex<Shop>>,
    address: String,
}

impl Server {
    fn new() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/latest/", listener.local_addr().unwrap());
        let shop = Arc::new(Mutex::new(Shop::default()));
        let theirs = shop.clone();
        std::thread::spawn(move || {
            for caller in listener.incoming().flatten() {
                let _ = serve(&caller, &theirs);
            }
        });
        Server { shop, address }
    }

    /// Puts a release on offer, signed with `key`.
    fn offer(&self, version: &str, program: &[u8], key: &Ed25519KeyPair) {
        let about = about(version, program);
        let mut shop = self.shop.lock().unwrap();
        let signature = key.sign(about.as_bytes()).as_ref().to_vec();
        shop.files.insert("dacos-update.txt".into(), about.into());
        shop.files.insert("dacos-update.sig".into(), signature);
        shop.files
            .insert("dacos-tempotec-v1".into(), program.into());
    }

    fn change(&self, how: impl FnOnce(&mut Shop)) {
        how(&mut self.shop.lock().unwrap());
    }

    /// What was asked for of programs since the last time.
    fn asked(&self) -> Vec<String> {
        let asked = std::mem::take(&mut self.shop.lock().unwrap().asked);
        let programs = asked.into_iter().filter(|a| a.contains("tempotec"));
        programs.collect()
    }
}

fn serve(caller: &TcpStream, shop: &Mutex<Shop>) -> std::io::Result<()> {
    let mut lines = BufReader::new(caller).lines();
    let first = lines.next().unwrap_or(Ok(String::new()))?;
    let mut from = 0;
    for line in lines {
        let line = line?.to_lowercase();
        if line.is_empty() {
            break;
        }
        if let Some(range) = line.strip_prefix("range: bytes=") {
            from = range.trim_end_matches('-').parse().unwrap();
        }
    }
    let name = first
        .split(' ')
        .nth(1)
        .unwrap_or("")
        .replace("/latest/", "");
    let mut shop = shop.lock().unwrap();
    shop.asked.push(format!("{name} {from}"));
    let Some(file) = shop.files.get(&name).cloned() else {
        let no = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        return (&*caller).write_all(no.as_bytes());
    };
    let whole = file.len();
    let (status, rest) = if from > 0 && !shop.no_ranges {
        let range = format!("Content-Range: bytes {from}-{}/{whole}\r\n", whole - 1);
        (format!("206 Partial Content\r\n{range}"), &file[from..])
    } else {
        ("200 OK\r\n".to_string(), &file[..])
    };
    let head = format!(
        "HTTP/1.1 {status}Content-Length: {}\r\nConnection: close\r\n\r\n",
        rest.len()
    );
    (&*caller).write_all(head.as_bytes())?;
    let most = if name.contains("tempotec") && !shop.hang_up_after.is_empty() {
        shop.hang_up_after.remove(0)
    } else {
        usize::MAX
    };
    drop(shop);
    (&*caller).write_all(&rest[..rest.len().min(most)])
}

fn about(version: &str, program: &[u8]) -> String {
    let sum = digest::digest(&digest::SHA256, program);
    let hex: String = sum.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "dacos-update 1\nversion {version}\nsize {}\nsha256 {hex}\nfuture thing\nnotes\nNew covers\nאלבומים\n",
        program.len()
    )
}

fn key(seed: u8) -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap()
}

fn public(key: &Ed25519KeyPair) -> [u8; 32] {
    key.public_key().as_ref().try_into().unwrap()
}

fn source(server: &Server, keys: &[&Ed25519KeyPair]) -> Source {
    let keys: Vec<_> = keys.iter().map(|key| public(key)).collect();
    Source::new(&server.address, &keys, Path::new("/etc/resolv.conf"))
}

/// Half a megabyte that is nothing in particular.
fn program(seed: u8) -> Vec<u8> {
    let mut n = u32::from(seed);
    let mut next = || {
        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (n >> 24) as u8
    };
    (0..512 * 1024).map(|_| next()).collect()
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let at = std::env::temp_dir().join(format!("dacos-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(&at).unwrap();
        Folder(at)
    }

    fn read(&self, name: &str) -> Option<Vec<u8>> {
        std::fs::read(self.0.join(name)).ok()
    }

    fn fetch(&self, source: &Source, release: &Release) -> Result<(), Trouble> {
        source.fetch(release, &self.0, &mut |_| (), &AtomicBool::new(false))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const V3: Version = Version([0, 3, 0]);

#[test]
fn versions_are_told_apart_by_their_numbers() {
    assert_eq!(Version::parse("0.3.0+3.edited (03761e0)"), Some(V3));
    assert!(Version([0, 10, 0]) > Version([0, 9, 9]));
    assert_eq!(Version([1, 0, 2]).to_string(), "1.0.2");
    for no in ["", "1.2", "1.2.3.4", "1.2.x", "1..2", "v1.2.3", "+1.2.3"] {
        assert_eq!(Version::parse(no), None, "{no:?}");
    }
}

#[test]
fn only_a_newer_version_signed_by_the_owner_is_offered() {
    let (ours, spare, theirs) = (key(1), key(2), key(3));
    let server = Server::new();
    let source = source(&server, &[&ours, &spare]);
    assert_eq!(source.look(V3), Err(Trouble::NotThere), "no release yet");

    for signed_by in [&ours, &spare] {
        server.offer("0.4.0", &program(1), signed_by);
        let release = source.look(V3).unwrap().unwrap();
        assert_eq!(release.version, Version([0, 4, 0]));
        assert_eq!(release.notes, ["New covers", "אלבומים"]);
    }
    for not_newer in ["0.3.0", "0.2.9"] {
        server.offer(not_newer, &program(1), &ours);
        assert_eq!(source.look(V3), Ok(None), "{not_newer}");
    }

    server.offer("0.4.0", &program(1), &theirs);
    assert_eq!(source.look(V3), Err(Trouble::NotGenuine), "another's key");
    server.offer("0.4.0", &program(1), &ours);
    server.change(|shop| {
        let text = shop.files.get_mut("dacos-update.txt").unwrap();
        *text = about("0.5.0", &program(1)).into();
    });
    assert_eq!(source.look(V3), Err(Trouble::NotGenuine), "a changed text");
    server.change(|shop| {
        shop.files.remove("dacos-update.sig");
    });
    assert!(source.look(V3).is_err(), "no signature");

    // A right signature does not make sense of nonsense.
    for text in ["", "dacos-update 2\n", "dacos-update 1\nversion 0.4.0\n"] {
        let signature = ours.sign(text.as_bytes());
        let read = update::genuine(text.as_bytes(), signature.as_ref(), &[public(&ours)]);
        assert_eq!(read, Err(Trouble::NotGenuine), "{text:?}");
    }
    // With no key built in nothing is genuine.
    let text = about("0.4.0", &program(1));
    let signature = ours.sign(text.as_bytes());
    let read = update::genuine(text.as_bytes(), signature.as_ref(), &[]);
    assert_eq!(read, Err(Trouble::NotGenuine));
}

#[test]
fn a_download_that_is_cut_off_goes_on_where_it_was() {
    let ours = key(1);
    let server = Server::new();
    let source = source(&server, &[&ours]);
    server.offer("0.4.0", &program(1), &ours);
    let release = source.look(V3).unwrap().unwrap();
    let folder = Folder::new("cut");
    server.change(|shop| shop.hang_up_after = vec![100_000, 50_000]);
    for have in [100_000, 150_000] {
        let cut = folder.fetch(&source, &release);
        assert!(matches!(cut, Err(Trouble::NoAnswer(_))), "{cut:?}");
        assert_eq!(folder.read("dacos-new.part").unwrap().len(), have);
        assert_eq!(folder.read("dacos-new"), None);
    }
    let mut last = 0;
    source
        .fetch(
            &release,
            &folder.0,
            &mut |have| {
                assert!(have >= last, "it only goes up");
                last = have;
            },
            &AtomicBool::new(false),
        )
        .unwrap();
    assert_eq!(last, release.size);
    assert_eq!(folder.read("dacos-new").unwrap(), program(1));
    assert_eq!(folder.read("dacos-new.part"), None);
    let asked = ["0", "100000", "150000"].map(|at| format!("dacos-tempotec-v1 {at}"));
    assert_eq!(server.asked(), asked);

    // A server that always sends everything is no trouble either.
    let folder = Folder::new("whole");
    server.change(|shop| {
        shop.hang_up_after = vec![100_000];
        shop.no_ranges = true;
    });
    assert!(folder.fetch(&source, &release).is_err());
    folder.fetch(&source, &release).unwrap();
    assert_eq!(folder.read("dacos-new").unwrap(), program(1));
}

#[test]
fn what_is_not_what_was_signed_is_thrown_away() {
    let ours = key(1);
    let server = Server::new();
    let source = source(&server, &[&ours]);
    server.offer("0.4.0", &program(1), &ours);
    let release = source.look(V3).unwrap().unwrap();
    let folder = Folder::new("wrong");

    // One byte of it, and then all of it.
    let mut changed = program(1);
    changed[300_000] ^= 1;
    for wrong in [changed, program(2)] {
        server.change(|shop| {
            shop.files.insert("dacos-tempotec-v1".into(), wrong);
        });
        assert_eq!(folder.fetch(&source, &release), Err(Trouble::Damaged));
        assert_eq!(folder.read("dacos-new"), None);
        assert_eq!(folder.read("dacos-new.part"), None);
    }

    // Parts of another version on the card are found out, and replaced.
    server.offer("0.4.0", &program(1), &ours);
    for left in [&program(2)[..200_000], &program(2)[..]] {
        std::fs::write(folder.0.join("dacos-new.part"), left).unwrap();
        folder.fetch(&source, &release).unwrap();
        assert_eq!(folder.read("dacos-new").unwrap(), program(1));
    }
    let too_long = [program(2), program(3)].concat();
    std::fs::write(folder.0.join("dacos-new.part"), too_long).unwrap();
    folder.fetch(&source, &release).unwrap();

    // Not more than the card can hold.
    let huge = Release {
        size: 1 << 60,
        ..release.clone()
    };
    let no_room = folder.fetch(&source, &huge);
    assert!(matches!(no_room, Err(Trouble::NoRoom(_))), "{no_room:?}");
}

#[test]
fn it_can_be_stopped() {
    let ours = key(1);
    let server = Server::new();
    let source = source(&server, &[&ours]);
    server.offer("0.4.0", &program(1), &ours);
    let release = source.look(V3).unwrap().unwrap();
    let folder = Folder::new("stopped");
    let stop = AtomicBool::new(false);
    let mut so_far = |have| stop.store(have > 100_000, Ordering::Relaxed);
    let ended = source.fetch(&release, &folder.0, &mut so_far, &stop);
    assert_eq!(ended, Err(Trouble::Stopped));
    folder.fetch(&source, &release).unwrap();
}

#[test]
fn words_are_left_for_the_start_script() {
    let folder = Folder::new("words");
    std::fs::write(folder.0.join("events.log"), "plays").unwrap();
    update::ask_for(&folder.0, Version([0, 4, 0])).unwrap();
    assert_eq!(folder.read("install").unwrap(), b"0.4.0\n");
    assert_eq!(folder.read("before/events.log").unwrap(), b"plays");
    update::ask_to_go_back(&folder.0, V3).unwrap();
    assert_eq!(folder.read("go-back").unwrap(), b"0.3.0\n");

    update::works(&folder.0).unwrap();
    std::fs::write(folder.0.join("trial"), "0.4.0\ntried\n").unwrap();
    update::works(&folder.0).unwrap();
    assert_eq!(folder.read("trial"), None);

    assert_eq!(update::taken_back(&folder.0), None);
    for (says, why) in [("failed", Why::Failed), ("asked", Why::Asked)] {
        std::fs::write(folder.0.join("went-back"), format!("0.4.0 {says}\n")).unwrap();
        let back = update::taken_back(&folder.0);
        assert_eq!(back, Some((Version([0, 4, 0]), why)));
    }
}

/// DACOS is started: its updates, when they have read what is there.
fn started(server: &Server, folder: &Folder, version: &str) -> Updater {
    let config = Config {
        folder: folder.0.clone(),
        version: version.to_string(),
        address: server.address.clone(),
        keys: vec![public(&key(1))],
        resolv_conf: "/etc/resolv.conf".into(),
        begin: || (),
    };
    let mut updates = Updater::start(config).unwrap();
    // The first thing it does is to write down which version this is.
    until(&mut updates, |_| {
        folder.read("updates").is_some_and(|text| !text.is_empty())
    });
    std::thread::sleep(std::time::Duration::from_millis(50));
    updates.tick(0);
    updates
}

fn kept(folder: &Folder) -> String {
    String::from_utf8(folder.read("updates").unwrap_or_default()).unwrap()
}

fn until(updates: &mut Updater, done: impl Fn(&updates::State) -> bool) {
    for _ in 0..1_000 {
        updates.tick(0);
        if done(updates.state()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("it does not come to that: {:?}", updates.state());
}

/// What `start.sh` does with a version that works, or one that does not.
fn start_script(folder: &Folder, works: bool) {
    let at = |name: &str| folder.0.join(name);
    std::fs::remove_file(at("install")).unwrap();
    if works {
        std::fs::rename(at("dacos-new"), at("dacos")).unwrap();
    } else {
        std::fs::remove_file(at("dacos-new")).unwrap();
        std::fs::write(at("went-back"), "0.4.0 failed\n").unwrap();
    }
}

#[test]
fn the_page_has_what_it_shows_from_here() {
    let ours = key(1);
    let server = Server::new();
    let folder = Folder::new("page");
    let rest = |s: &updates::State| !matches!(s.stage, Stage::Looking | Stage::Downloading(_));
    let mut updates = started(&server, &folder, "0.3.0+5 (abc)");
    assert_eq!(
        (updates.state().news.clone(), updates.state().looked),
        (None, None)
    );

    // Nobody answers: shown only to who asked.
    updates.look(false);
    std::thread::sleep(std::time::Duration::from_millis(100));
    until(&mut updates, rest);
    assert_eq!(updates.state().stage, Stage::Rest);
    updates.look(true);
    assert_eq!(updates.state().stage, Stage::Looking);
    until(&mut updates, rest);
    assert_eq!(
        updates.state().stage,
        Stage::Failed(updates::Trouble::NoAnswer)
    );
    assert_eq!(updates.state().looked, None);

    server.offer("0.4.0", &program(1), &ours);
    updates.look(false);
    until(&mut updates, |s| s.offer.is_some());
    let offer = updates.state().offer.clone().unwrap();
    assert_eq!((offer.version.as_str(), offer.declined), ("0.4.0", false));
    assert!(updates.state().untold);
    assert!(!updates.install(), "it is not there yet");

    // DACOS is ended in the middle of it. Afterwards it is known without
    // asking again, and what has come is not asked for again.
    server.change(|shop| shop.hang_up_after = vec![200_000]);
    updates.download();
    until(&mut updates, rest);
    assert!(matches!(updates.state().stage, Stage::Failed(_)));
    drop(updates);
    let mut updates = started(&server, &folder, "0.3.0+5 (abc)");
    until(&mut updates, |s| s.offer.is_some());
    assert!(updates.state().untold, "it was never said");
    assert!(updates.state().looked.is_some());
    updates.told();
    server.asked();
    updates.download();
    until(&mut updates, |s| s.stage == Stage::Ready);
    assert_eq!(server.asked(), ["dacos-tempotec-v1 200000"]);

    // Said once, and still downloaded after another start.
    updates.look_by_itself(false);
    until(&mut updates, |_| kept(&folder).contains("look off"));
    drop(updates);
    let mut updates = started(&server, &folder, "0.3.0+5 (abc)");
    until(&mut updates, |s| s.stage == Stage::Ready);
    assert!(!updates.state().untold && !updates.state().by_itself);
    assert!(updates.install());
    assert_eq!(folder.read("install").unwrap(), b"0.4.0\n");

    // It works: said once, and what it was read from is gone.
    start_script(&folder, true);
    let mut updates = started(&server, &folder, "0.4.0 (def)");
    until(&mut updates, |s| s.news == Some(News::Installed));
    until(&mut updates, |_| folder.read("dacos-update.txt").is_none());
    assert_eq!(updates.state().offer, None);
    updates.told();
    until(&mut updates, |_| kept(&folder).contains("running 0.4.0"));
    drop(updates);
    assert_eq!(started(&server, &folder, "0.4.0 (def)").state().news, None);
}

#[test]
fn a_version_that_was_taken_back_is_not_offered_again() {
    let ours = key(1);
    let server = Server::new();
    let folder = Folder::new("back");
    server.offer("0.4.0", &program(1), &ours);
    let mut updates = started(&server, &folder, "0.3.0");
    updates.look(true);
    until(&mut updates, |s| s.offer.is_some());
    updates.download();
    until(&mut updates, |s| s.stage == Stage::Ready);
    assert!(updates.install());
    drop(updates);

    // It ended before it could write down that it was there.
    start_script(&folder, false);
    let mut updates = started(&server, &folder, "0.3.0");
    until(&mut updates, |s| s.unfit.as_deref() == Some("0.4.0"));
    let went_back = Some(News::WentBack("0.4.0".to_string()));
    assert_eq!(updates.state().news, went_back);
    assert_eq!(updates.state().offer, None);
    updates.told();
    updates.look(true);
    until(&mut updates, |s| s.stage == Stage::Rest);
    assert_eq!(updates.state().offer, None);
    // The next one is.
    server.offer("0.4.1", &program(2), &ours);
    updates.look(true);
    until(&mut updates, |s| s.offer.is_some());
    assert!(updates.state().untold && updates.state().unfit.is_none());
    drop(updates);

    // Gone back from by choice: it is there, and not pressed on anybody.
    std::fs::write(folder.0.join("went-back"), "0.4.1 asked\n").unwrap();
    let mut updates = started(&server, &folder, "0.3.0");
    until(&mut updates, |s| s.offer.is_some());
    let state = updates.state();
    assert!(state.offer.as_ref().unwrap().declined && !state.untold);
    assert_eq!(state.news, None);
}

#[test]
fn the_version_before_is_asked_what_it_is() {
    use std::os::unix::fs::PermissionsExt;
    let server = Server::new();
    let folder = Folder::new("before");
    let before = folder.0.join("dacos-before");
    std::fs::write(&before, "#!/bin/sh\necho 'dacos 0.2.0 (abc)'\n").unwrap();
    let all = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(&before, all).unwrap();
    let mut updates = started(&server, &folder, "0.3.0");
    until(&mut updates, |s| s.before.as_deref() == Some("0.2.0"));
    assert!(updates.go_back());
    assert_eq!(folder.read("go-back").unwrap(), b"0.3.0\n");
}
