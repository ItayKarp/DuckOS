//! A Telegram that is not there. It reads what it is asked and answers in
//! Telegram's own way, so everything above the encryption is tested as it
//! is. What goes wrong is laid down beforehand.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use grammers_tl_types as tl;
use tl::{Deserializable, Identifiable, Serializable, enums, functions as ask, types};

use super::line::{AuthKey, Dial, Error, Line};

/// The listener's number there.
pub const ME: i64 = 7;
pub const CODE: &str = "24680";

#[derive(Clone)]
pub struct There {
    /// "me", or as the player names chats.
    pub chat: String,
    pub message: i32,
    pub file: i64,
    pub title: String,
    pub artist: String,
    pub seconds: i32,
    pub name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
    /// Where the file is, and where its message says it is.
    pub centre: i32,
    pub said_centre: i32,
    pub protected: bool,
    pub tiny: Option<Vec<u8>>,
    pub picture: Option<Vec<u8>>,
    pub own_cover: Option<Vec<u8>>,
}

pub struct World {
    /// Where the account is.
    pub home: i32,
    /// Somebody has scanned the code.
    pub scanned: bool,
    /// It has a two-step password, and so many tries at it are wrong.
    pub password: Option<u32>,
    /// The keys that open the account, by data centre.
    pub keys: Vec<(i32, AuthKey)>,
    /// Bots ("u…"), people ("p…" here only), groups and channels.
    pub chats: Vec<(String, String)>,
    pub songs: Vec<There>,
    pub ad: Option<&'static str>,
    /// What comes of the next requests of these names.
    pub faults: VecDeque<(&'static str, Error)>,
    pub asked: Vec<(i32, &'static str)>,
    /// A file's reference is good while it is this.
    pub reference: u8,
    /// Nothing can be reached.
    pub off: bool,
    next_key: u8,
    passes: BTreeMap<Vec<u8>, i32>,
}

#[derive(Clone)]
pub struct Script(pub Arc<Mutex<World>>);

impl Script {
    pub fn new() -> Script {
        Script(Arc::new(Mutex::new(World {
            home: 4,
            scanned: false,
            password: None,
            keys: Vec::new(),
            chats: Vec::new(),
            songs: Vec::new(),
            ad: None,
            faults: VecDeque::new(),
            asked: Vec::new(),
            reference: 1,
            off: false,
            next_key: 1,
            passes: BTreeMap::new(),
        })))
    }

    pub fn world(&self) -> MutexGuard<'_, World> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How often something was asked for.
    pub fn count(&self, name: &str) -> usize {
        let world = self.world();
        world
            .asked
            .iter()
            .filter(|(_, asked)| *asked == name)
            .count()
    }
}

impl Dial for Script {
    fn open(&self, to: SocketAddr, key: Option<AuthKey>) -> Result<Box<dyn Line>, Error> {
        let mut world = self.world();
        if world.off {
            return Err(Error::net("no route"));
        }
        // Data centre 4 is at 10.0.0.4, once the first one has said so.
        let std::net::IpAddr::V4(address) = to.ip() else {
            panic!("{to}");
        };
        let centre = match address.octets() {
            [10, 0, 0, centre] => i32::from(centre),
            [149, 154, 167, 91] => 4,
            _ => 2,
        };
        let key = key.unwrap_or_else(|| {
            world.next_key += 1;
            [world.next_key; 256]
        });
        Ok(Box::new(Wire {
            script: self.clone(),
            centre,
            key,
            answers: HashMap::new(),
            next: 0,
            told: false,
        }))
    }
}

struct Wire {
    script: Script,
    centre: i32,
    key: AuthKey,
    answers: HashMap<u64, Result<Vec<u8>, Error>>,
    next: u64,
    told: bool,
}

impl Line for Wire {
    fn send(&mut self, body: Vec<u8>) -> Result<u64, Error> {
        let mut world = self.script.world();
        if world.off {
            return Err(Error::net("no route"));
        }
        self.next += 1;
        let answer = world.answer(self.centre, self.key, &body);
        self.answers.insert(self.next, answer);
        Ok(self.next)
    }

    fn wait(&mut self, ticket: u64) -> Result<Vec<u8>, Error> {
        self.answers.remove(&ticket).expect("it was sent")
    }

    fn listen(&mut self) -> Result<(), Error> {
        std::thread::sleep(Duration::from_millis(5));
        Ok(())
    }

    fn news(&mut self) -> Vec<Vec<u8>> {
        if self.script.world().scanned && !std::mem::replace(&mut self.told, true) {
            return vec![enums::Update::LoginToken.to_bytes()];
        }
        Vec::new()
    }

    fn key(&self) -> AuthKey {
        self.key
    }
}

fn said(word: &str) -> Error {
    Error::Said(word.to_string())
}

/// The request, if it is this one.
fn is<R: Deserializable + Identifiable>(body: &[u8]) -> Option<R> {
    let id = u32::from_le_bytes(body[..4].try_into().unwrap());
    (id == R::CONSTRUCTOR_ID).then(|| R::from_bytes(&body[4..]).expect("it can be read"))
}

fn number(chat: &str) -> i64 {
    chat[1..].parse().unwrap()
}

/// As it is in the player's names: people and bots are both "u…".
fn as_named(chat: &str) -> String {
    chat.replacen('p', "u", 1)
}

fn peer(chat: &str) -> enums::Peer {
    match chat.as_bytes()[0] {
        b'm' => types::PeerUser { user_id: ME }.into(),
        b'g' => types::PeerChat {
            chat_id: number(chat),
        }
        .into(),
        b'c' => types::PeerChannel {
            channel_id: number(chat),
        }
        .into(),
        _ => types::PeerUser {
            user_id: number(chat),
        }
        .into(),
    }
}

/// Whom the player means. The hash it gives has to be right.
fn meant(peer: &enums::InputPeer) -> Option<String> {
    use enums::InputPeer;
    match peer {
        InputPeer::PeerSelf => Some("me".to_string()),
        InputPeer::User(p) if p.access_hash == p.user_id * 10 => Some(format!("u{}", p.user_id)),
        InputPeer::Chat(p) => Some(format!("g{}", p.chat_id)),
        InputPeer::Channel(p) if p.access_hash == p.channel_id * 10 => {
            Some(format!("c{}", p.channel_id))
        }
        _ => None,
    }
}

/// Fields nobody here looks at are zero: made from bytes, as there are
/// dozens of them.
fn user(id: i64, name: &str, bot: bool) -> enums::User {
    let mut bytes = Vec::new();
    let me = id == ME;
    let flags = u32::from(me) << 10 | u32::from(bot) << 14 | 0b11;
    bytes.extend(flags.to_bytes());
    bytes.extend(0u32.to_bytes());
    bytes.extend(id.to_bytes());
    bytes.extend((id * 10).to_bytes());
    bytes.extend(name.to_string().to_bytes());
    if bot {
        bytes.extend(1i32.to_bytes());
    }
    enums::User::User(types::User::from_bytes(&bytes).unwrap())
}

fn channel(id: i64, name: &str) -> enums::Chat {
    let mut bytes = Vec::new();
    bytes.extend((1u32 << 5 | 1 << 13).to_bytes());
    bytes.extend(0u32.to_bytes());
    bytes.extend(id.to_bytes());
    bytes.extend((id * 10).to_bytes());
    bytes.extend(name.to_string().to_bytes());
    bytes.extend(enums::ChatPhoto::Empty.to_bytes());
    bytes.extend(0i32.to_bytes());
    enums::Chat::Channel(types::Channel::from_bytes(&bytes).unwrap())
}

fn group(id: i64, name: &str) -> enums::Chat {
    let mut bytes = Vec::new();
    bytes.extend(0u32.to_bytes());
    bytes.extend(id.to_bytes());
    bytes.extend(name.to_string().to_bytes());
    bytes.extend(enums::ChatPhoto::Empty.to_bytes());
    bytes.extend([0; 12]);
    enums::Chat::Chat(types::Chat::from_bytes(&bytes).unwrap())
}

impl There {
    fn message(&self, reference: u8) -> enums::Message {
        let mut thumbs: Vec<enums::PhotoSize> = Vec::new();
        if let Some(tiny) = &self.tiny {
            let bytes = tiny.clone();
            let r#type = "i".to_string();
            thumbs.push(types::PhotoStrippedSize { r#type, bytes }.into());
        }
        if let Some(picture) = &self.picture {
            for (r#type, side) in [("s", 90), ("m", 300)] {
                let size = picture.len() as i32;
                let r#type = r#type.to_string();
                let (w, h) = (side, side);
                thumbs.push(types::PhotoSize { r#type, w, h, size }.into());
            }
        }
        let some = |text: &String| (!text.is_empty()).then(|| text.clone());
        let audio = types::DocumentAttributeAudio {
            voice: false,
            duration: self.seconds,
            title: some(&self.title),
            performer: some(&self.artist),
            waveform: None,
        };
        let name = types::DocumentAttributeFilename {
            file_name: self.name.clone(),
        };
        let document = types::Document {
            id: self.file,
            access_hash: self.file * 10,
            file_reference: vec![reference],
            date: 0,
            mime_type: self.mime.clone(),
            size: self.bytes.len() as i64,
            thumbs: (!thumbs.is_empty()).then_some(thumbs),
            video_thumbs: None,
            dc_id: self.said_centre,
            attributes: vec![audio.into(), name.into()],
        };
        let media = types::MessageMediaDocument {
            nopremium: false,
            spoiler: false,
            video: false,
            round: false,
            voice: false,
            document: Some(document.into()),
            alt_documents: None,
            video_cover: None,
            video_timestamp: None,
            ttl_seconds: None,
        };
        let mut bytes = Vec::new();
        bytes.extend((u32::from(self.protected) << 26 | 1 << 9).to_bytes());
        bytes.extend(0u32.to_bytes());
        bytes.extend(self.message.to_bytes());
        bytes.extend(peer(&self.chat).to_bytes());
        // The newer, the higher its number.
        bytes.extend((1_000_000 + self.message).to_bytes());
        bytes.extend(String::new().to_bytes());
        bytes.extend(enums::MessageMedia::from(media).to_bytes());
        enums::Message::Message(types::Message::from_bytes(&bytes).unwrap())
    }
}

impl World {
    fn people(&self) -> (Vec<enums::User>, Vec<enums::Chat>) {
        let mut users = vec![user(ME, "Me", false)];
        let mut chats = Vec::new();
        for (id, name) in &self.chats {
            match id.as_bytes()[0] {
                b'u' => users.push(user(number(id), name, true)),
                b'p' => users.push(user(number(id), name, false)),
                b'g' => chats.push(group(number(id), name)),
                _ => chats.push(channel(number(id), name)),
            }
        }
        (users, chats)
    }

    fn slice(&self, mut songs: Vec<&There>, before: i32, limit: i32) -> enums::messages::Messages {
        songs.sort_by_key(|song| -song.message);
        let count = songs.len() as i32;
        let songs = songs
            .into_iter()
            .filter(|song| before == 0 || song.message < before);
        let songs: Vec<_> = songs.take(limit as usize).collect();
        let (users, chats) = self.people();
        types::messages::MessagesSlice {
            inexact: false,
            count,
            next_rate: songs.last().map(|song| song.message),
            offset_id_offset: None,
            search_flood: None,
            messages: songs.iter().map(|s| s.message(self.reference)).collect(),
            topics: Vec::new(),
            chats,
            users,
        }
        .into()
    }

    fn config() -> types::Config {
        let mut bytes = Vec::new();
        let zero = |n: usize, bytes: &mut Vec<u8>| bytes.extend(vec![0; 4 * n]);
        zero(3, &mut bytes);
        bytes.extend(false.to_bytes());
        bytes.extend(2i32.to_bytes());
        let option = |id: i32| {
            enums::DcOption::from(types::DcOption {
                ipv6: false,
                media_only: false,
                tcpo_only: false,
                cdn: false,
                r#static: false,
                this_port_only: false,
                id,
                ip_address: format!("10.0.0.{id}"),
                port: 443,
                secret: None,
            })
        };
        let options: Vec<_> = (1..=5).map(option).collect();
        bytes.extend(options.to_bytes());
        bytes.extend(String::new().to_bytes());
        // Up to the first word again there are 21 numbers.
        zero(21, &mut bytes);
        bytes.extend(String::new().to_bytes());
        zero(2, &mut bytes);
        // The covers are at the third.
        bytes.extend(3i32.to_bytes());
        types::Config::from_bytes(&bytes).expect("a config")
    }

    fn enter(&mut self, centre: i32, key: AuthKey) -> enums::auth::Authorization {
        self.keys.push((centre, key));
        types::auth::Authorization {
            setup_password_required: false,
            otherwise_relogin_days: None,
            tmp_sessions: None,
            future_auth_token: None,
            user: user(ME, "Me", false),
        }
        .into()
    }

    fn token(&mut self, centre: i32, key: AuthKey) -> Result<enums::auth::LoginToken, Error> {
        if !self.scanned {
            let n = self.asked.len() as u8;
            let token = vec![n; 36];
            // Of course nobody's clock is right.
            return Ok(types::auth::LoginToken { expires: 5, token }.into());
        }
        if centre != self.home {
            let dc_id = self.home;
            let token = vec![9; 4];
            return Ok(types::auth::LoginTokenMigrateTo { dc_id, token }.into());
        }
        if self.password.is_some() {
            return Err(said("SESSION_PASSWORD_NEEDED"));
        }
        let authorization = self.enter(centre, key);
        Ok(types::auth::LoginTokenSuccess { authorization }.into())
    }

    fn answer(&mut self, centre: i32, key: AuthKey, body: &[u8]) -> Result<Vec<u8>, Error> {
        let id = u32::from_le_bytes(body[..4].try_into().unwrap());
        let name = tl::name_for_id(id);
        self.asked.push((centre, name));
        if let Some(at) = self.faults.iter().position(|(of, _)| *of == name) {
            return Err(self.faults.remove(at).unwrap().1);
        }
        if id == ask::InvokeWithLayer::<ask::InitConnection<ask::help::GetConfig>>::CONSTRUCTOR_ID {
            return Ok(enums::Config::Config(Self::config()).to_bytes());
        }

        // What can be asked by anybody.
        if is::<ask::auth::ExportLoginToken>(body).is_some() {
            return self.token(centre, key).map(|t| t.to_bytes());
        }
        if let Some(import) = is::<ask::auth::ImportLoginToken>(body) {
            assert_eq!(import.token, [9; 4]);
            return self.token(centre, key).map(|t| t.to_bytes());
        }
        if let Some(send) = is::<ask::auth::SendCode>(body) {
            if centre != self.home {
                return Err(said(&format!("PHONE_MIGRATE_{}", self.home)));
            }
            if send.phone_number != "+972500000" {
                return Err(said("PHONE_NUMBER_INVALID"));
            }
            let sent = types::auth::SentCode {
                r#type: types::auth::SentCodeTypeApp { length: 5 }.into(),
                phone_code_hash: "hash".to_string(),
                next_type: None,
                timeout: None,
            };
            return Ok(enums::auth::SentCode::from(sent).to_bytes());
        }
        if let Some(sign_in) = is::<ask::auth::SignIn>(body) {
            assert_eq!(sign_in.phone_code_hash, "hash");
            if sign_in.phone_code.as_deref() != Some(CODE) {
                return Err(said("PHONE_CODE_INVALID"));
            }
            if self.password.is_some() {
                return Err(said("SESSION_PASSWORD_NEEDED"));
            }
            return Ok(self.enter(centre, key).to_bytes());
        }
        if is::<ask::account::GetPassword>(body).is_some() {
            let how = types::PasswordKdfAlgoSha256Sha256Pbkdf2Hmacsha512iter100000Sha256ModPow {
                salt1: vec![1; 8],
                salt2: vec![2; 16],
                g: 3,
                p: include_bytes!("prime.bin").to_vec(),
            };
            let password = types::account::Password {
                has_recovery: false,
                has_secure_values: false,
                has_password: true,
                current_algo: Some(how.into()),
                srp_b: Some(vec![5; 256]),
                srp_id: Some(77),
                hint: None,
                email_unconfirmed_pattern: None,
                new_algo: enums::PasswordKdfAlgo::Unknown,
                new_secure_algo: enums::SecurePasswordKdfAlgo::Unknown,
                secure_random: Vec::new(),
                pending_reset_date: None,
                login_email_pattern: None,
            };
            return Ok(enums::account::Password::from(password).to_bytes());
        }
        if let Some(check) = is::<ask::auth::CheckPassword>(body) {
            let enums::InputCheckPasswordSrp::Srp(proof) = check.password else {
                panic!("no proof");
            };
            assert_eq!((proof.srp_id, proof.a.len(), proof.m1.len()), (77, 256, 32));
            let wrong = self.password.as_mut().expect("there is one");
            if *wrong > 0 {
                *wrong -= 1;
                return Err(said("PASSWORD_HASH_INVALID"));
            }
            return Ok(self.enter(centre, key).to_bytes());
        }
        if let Some(import) = is::<ask::auth::ImportAuthorization>(body) {
            assert_eq!(
                (import.id, self.passes.remove(&import.bytes)),
                (ME, Some(centre))
            );
            return Ok(self.enter(centre, key).to_bytes());
        }

        // What only the account can ask.
        if !self.keys.contains(&(centre, key)) {
            return Err(said("AUTH_KEY_UNREGISTERED"));
        }
        if is::<ask::auth::LogOut>(body).is_some() {
            self.keys.retain(|there| *there != (centre, key));
            let out = types::auth::LoggedOut {
                future_auth_token: None,
            };
            return Ok(enums::auth::LoggedOut::from(out).to_bytes());
        }
        if let Some(export) = is::<ask::auth::ExportAuthorization>(body) {
            assert_eq!(centre, self.home);
            let bytes = vec![self.passes.len() as u8, export.dc_id as u8];
            self.passes.insert(bytes.clone(), export.dc_id);
            let pass = types::auth::ExportedAuthorization { id: ME, bytes };
            return Ok(enums::auth::ExportedAuthorization::from(pass).to_bytes());
        }
        if let Some(search) = is::<ask::messages::SearchGlobal>(body) {
            let songs = self
                .songs
                .iter()
                .filter(|song| match song.chat.as_bytes()[0] {
                    // As it was seen to be, saved messages are left out here.
                    b'u' | b'p' => search.users_only,
                    b'g' => search.groups_only,
                    b'c' => search.broadcasts_only,
                    _ => false,
                });
            let slice = self.slice(songs.collect(), search.offset_id, search.limit);
            return Ok(slice.to_bytes());
        }
        if is::<ask::messages::GetDialogs>(body).is_some() {
            let (users, chats) = self.people();
            let dialogs = types::messages::Dialogs {
                dialogs: self.chats.iter().map(|(id, _)| dialog(id)).collect(),
                messages: Vec::new(),
                chats,
                users,
            };
            return Ok(enums::messages::Dialogs::from(dialogs).to_bytes());
        }
        if let Some(search) = is::<ask::messages::Search>(body) {
            let Some(chat) = meant(&search.peer) else {
                return Err(said("PEER_ID_INVALID"));
            };
            let songs = self.songs.iter().filter(|s| as_named(&s.chat) == chat);
            let songs = songs.filter(|s| s.message > search.min_id);
            let slice = self.slice(songs.collect(), search.offset_id, search.limit);
            return Ok(slice.to_bytes());
        }
        let ids = is::<ask::channels::GetMessages>(body)
            .map(|get| get.id)
            .or_else(|| is::<ask::messages::GetMessages>(body).map(|get| get.id));
        if let Some(ids) = ids {
            let wanted = |song: &&There| {
                let id = types::InputMessageId { id: song.message }.into();
                ids.contains(&id)
            };
            return Ok(self
                .slice(self.songs.iter().filter(wanted).collect(), 0, 10)
                .to_bytes());
        }
        if is::<ask::messages::GetSponsoredMessages>(body).is_some() {
            let Some(text) = self.ad else {
                return Ok(enums::messages::SponsoredMessages::Empty.to_bytes());
            };
            let ad = types::SponsoredMessage {
                recommended: false,
                can_report: true,
                random_id: vec![4, 2],
                url: "https://t.me/harbour".to_string(),
                title: "Harbour Records".to_string(),
                message: text.to_string(),
                entities: None,
                photo: None,
                media: None,
                color: None,
                button_text: "Open".to_string(),
                sponsor_info: None,
                additional_info: None,
                min_display_duration: None,
                max_display_duration: None,
            };
            let all = types::messages::SponsoredMessages {
                posts_between: None,
                start_delay: None,
                between_delay: None,
                messages: vec![ad.into()],
                chats: Vec::new(),
                users: Vec::new(),
            };
            return Ok(enums::messages::SponsoredMessages::from(all).to_bytes());
        }
        if let Some(view) = is::<ask::messages::ViewSponsoredMessage>(body) {
            assert_eq!(view.random_id, [4, 2]);
            return Ok(true.to_bytes());
        }
        if let Some(click) = is::<ask::messages::ClickSponsoredMessage>(body) {
            assert_eq!(click.random_id, [4, 2]);
            return Ok(true.to_bytes());
        }
        if let Some(get) = is::<ask::upload::GetFile>(body) {
            let enums::InputFileLocation::InputDocumentFileLocation(at) = get.location else {
                panic!("another kind of file");
            };
            if at.file_reference != [self.reference] {
                return Err(said("FILE_REFERENCE_EXPIRED"));
            }
            let song = self.songs.iter().find(|song| song.file == at.id).unwrap();
            assert_eq!(at.access_hash, song.file * 10);
            if song.centre != centre {
                return Err(said(&format!("FILE_MIGRATE_{}", song.centre)));
            }
            assert_eq!(get.offset % i64::from(get.limit), 0, "a crooked piece");
            let bytes = match at.thumb_size.as_str() {
                "" => &song.bytes,
                "m" => song.picture.as_ref().unwrap(),
                other => panic!("a picture called {other}"),
            };
            let from = (get.offset as usize).min(bytes.len());
            let to = (from + get.limit as usize).min(bytes.len());
            let file = types::upload::File {
                r#type: enums::storage::FileType::FilePartial,
                mtime: 0,
                bytes: bytes[from..to].to_vec(),
            };
            return Ok(enums::upload::File::from(file).to_bytes());
        }
        if let Some(get) = is::<ask::upload::GetWebFile>(body) {
            assert_eq!(centre, 3);
            let enums::InputWebFileLocation::InputWebFileAudioAlbumThumbLocation(at) = get.location
            else {
                panic!("another kind of picture");
            };
            let Some(enums::InputDocument::Document(document)) = at.document else {
                panic!("of no song");
            };
            let song = self.songs.iter().find(|s| s.file == document.id).unwrap();
            let Some(cover) = &song.own_cover else {
                return Err(said("WEBFILE_NOT_AVAILABLE"));
            };
            let file = types::upload::WebFile {
                size: cover.len() as i32,
                mime_type: "image/jpeg".to_string(),
                file_type: enums::storage::FileType::FileJpeg,
                mtime: 0,
                bytes: cover[get.offset as usize..].to_vec(),
            };
            return Ok(enums::upload::WebFile::from(file).to_bytes());
        }
        panic!("nobody taught it {name}");
    }
}

fn dialog(chat: &str) -> enums::Dialog {
    let settings = types::PeerNotifySettings {
        show_previews: None,
        silent: None,
        mute_until: None,
        ios_sound: None,
        android_sound: None,
        other_sound: None,
        stories_muted: None,
        stories_hide_sender: None,
        stories_ios_sound: None,
        stories_android_sound: None,
        stories_other_sound: None,
    };
    types::Dialog {
        pinned: false,
        unread_mark: false,
        view_forum_as_messages: false,
        peer: peer(chat),
        top_message: 1,
        read_inbox_max_id: 0,
        read_outbox_max_id: 0,
        unread_count: 0,
        unread_mentions_count: 0,
        unread_reactions_count: 0,
        unread_poll_votes_count: 0,
        notify_settings: settings.into(),
        pts: None,
        draft: None,
        folder_id: None,
        ttl_period: None,
    }
    .into()
}
