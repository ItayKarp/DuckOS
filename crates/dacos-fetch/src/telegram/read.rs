//! What Telegram's answers mean here: chats, and the songs in messages.

use std::collections::BTreeMap;

use grammers_tl_types as tl;
use tl::enums::{Document, DocumentAttribute, InputPeer, Message, MessageMedia, PhotoSize, User};

use super::NAME;
use super::session::Session;
use crate::PLAYED;
use crate::source::{Key, Song};

/// The listener's own chat with nobody.
pub const SAVED: &str = "me";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Saved,
    Bot,
    Person,
    Group,
    Channel,
}

/// A chat with anybody or anything. It goes by the kind of its number and
/// the number: "u123", "g123", "c123".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chat {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    /// Nothing in it is to be saved.
    pub protected: bool,
}

/// The chats that came with an answer.
#[derive(Default)]
pub struct Chats {
    pub known: BTreeMap<String, Chat>,
    /// The listener's own number, once it was seen.
    me: Option<i64>,
}

fn clean(text: &str) -> String {
    let text: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(300)
        .collect();
    text.trim().to_string()
}

impl Chats {
    /// Takes in who is in an answer, and keeps what is needed to ask about
    /// them again.
    pub fn learn(&mut self, session: &Session, users: Vec<User>, chats: Vec<tl::enums::Chat>) {
        let mut hashes = Vec::new();
        for user in users {
            let User::User(user) = user else {
                continue;
            };
            if user.is_self {
                self.me = Some(user.id);
                self.put(SAVED.to_string(), Kind::Saved, "Saved Messages", false);
                continue;
            }
            let id = format!("u{}", user.id);
            // The hash of one that is only half described is good for
            // nothing.
            if let Some(hash) = user.access_hash.filter(|_| !user.min) {
                hashes.push((id.clone(), hash));
            }
            let names = [user.first_name, user.last_name];
            let name = names.into_iter().flatten().collect::<Vec<_>>().join(" ");
            let kind = if user.bot { Kind::Bot } else { Kind::Person };
            let name = if user.deleted {
                "Deleted Account"
            } else {
                &name
            };
            self.put(id, kind, name, false);
        }
        for chat in chats {
            match chat {
                tl::enums::Chat::Chat(chat) => {
                    let id = format!("g{}", chat.id);
                    self.put(id, Kind::Group, &chat.title, chat.noforwards);
                }
                tl::enums::Chat::Channel(chat) => {
                    let id = format!("c{}", chat.id);
                    if let Some(hash) = chat.access_hash.filter(|_| !chat.min) {
                        hashes.push((id.clone(), hash));
                    }
                    let group = chat.megagroup || chat.gigagroup;
                    let kind = if group { Kind::Group } else { Kind::Channel };
                    self.put(id, kind, &chat.title, chat.noforwards);
                }
                _ => {}
            }
        }
        session.learn_hashes(hashes.into_iter());
    }

    fn put(&mut self, id: String, kind: Kind, name: &str, protected: bool) {
        let name = clean(name);
        let chat = Chat {
            id: id.clone(),
            kind,
            name,
            protected,
        };
        self.known.insert(id, chat);
    }

    /// Which chat this is.
    pub fn id_of(&self, peer: &tl::enums::Peer) -> String {
        match peer {
            tl::enums::Peer::User(p) if Some(p.user_id) == self.me => SAVED.to_string(),
            tl::enums::Peer::User(p) => format!("u{}", p.user_id),
            tl::enums::Peer::Chat(p) => format!("g{}", p.chat_id),
            tl::enums::Peer::Channel(p) => format!("c{}", p.channel_id),
        }
    }
}

/// How Telegram wants to hear of a chat; `None` if it was never seen by this
/// account.
pub fn peer(session: &Session, id: &str) -> Option<InputPeer> {
    if id == SAVED {
        return Some(InputPeer::PeerSelf);
    }
    let number: i64 = id.get(1..)?.parse().ok()?;
    let peer = match id.as_bytes()[0] {
        b'u' => tl::types::InputPeerUser {
            user_id: number,
            access_hash: session.hash(id)?,
        }
        .into(),
        b'g' => tl::types::InputPeerChat { chat_id: number }.into(),
        b'c' => tl::types::InputPeerChannel {
            channel_id: number,
            access_hash: session.hash(id)?,
        }
        .into(),
        _ => return None,
    };
    Some(peer)
}

/// An answer with messages in it.
pub struct Page {
    pub messages: Vec<Message>,
    /// How many there are in all.
    pub count: usize,
    /// Where a search over all chats goes on, or 0.
    pub rate: i32,
}

pub fn page(session: &Session, answer: tl::enums::messages::Messages, chats: &mut Chats) -> Page {
    use tl::enums::messages::Messages;
    let (messages, count, rate, users, others) = match answer {
        Messages::Messages(m) => {
            let count = m.messages.len() as i32;
            (m.messages, count, 0, m.users, m.chats)
        }
        Messages::Slice(m) => {
            let rate = m.next_rate.unwrap_or(0);
            (m.messages, m.count, rate, m.users, m.chats)
        }
        Messages::ChannelMessages(m) => (m.messages, m.count, 0, m.users, m.chats),
        Messages::NotModified(m) => (Vec::new(), m.count, 0, Vec::new(), Vec::new()),
    };
    chats.learn(session, users, others);
    Page {
        messages,
        count: count.max(0) as usize,
        rate,
    }
}

/// A song in a message.
#[derive(Debug, Clone)]
pub struct Found {
    pub song: Song,
    pub message: i32,
    pub date: i32,
    /// The chat it is in.
    pub chat: String,
    pub protected: bool,
    pub document: tl::types::Document,
}

/// The kind of file, as the ending of its name: "flac".
fn kind(file: &str, mime: &str) -> String {
    let ending = file.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    let by_name = ending.filter(|e| (2..=4).contains(&e.len()) && e.is_ascii());
    let by_mime = match mime.to_ascii_lowercase().as_str() {
        "audio/flac" | "audio/x-flac" => "flac",
        "audio/mpeg" | "audio/mp3" | "audio/mpeg3" | "audio/x-mpeg-3" => "mp3",
        "audio/wav" | "audio/x-wav" | "audio/wave" | "audio/vnd.wave" => "wav",
        "audio/ogg" | "audio/opus" => "ogg",
        "audio/mp4" | "audio/m4a" | "audio/x-m4a" | "audio/aac" => "m4a",
        _ => "",
    };
    match by_name {
        // What the name says counts, if it says something of sound.
        Some(name) if PLAYED.contains(&name.as_str()) || by_mime.is_empty() => name,
        _ if by_mime.is_empty() => "audio".to_string(),
        _ => by_mime.to_string(),
    }
}

/// The song in a message, if there is one.
pub fn song(message: &Message, chats: &Chats) -> Option<Found> {
    let Message::Message(message) = message else {
        return None;
    };
    let Some(MessageMedia::Document(media)) = &message.media else {
        return None;
    };
    let Some(Document::Document(document)) = &media.document else {
        return None;
    };
    let (mut title, mut artist, mut seconds) = (String::new(), String::new(), 0);
    let (mut file, mut sound) = (String::new(), false);
    for attribute in &document.attributes {
        match attribute {
            DocumentAttribute::Audio(a) if !a.voice => {
                title = clean(a.title.as_deref().unwrap_or_default());
                artist = clean(a.performer.as_deref().unwrap_or_default());
                seconds = a.duration.max(0) as u32;
                sound = true;
            }
            DocumentAttribute::Filename(name) => file = clean(&name.file_name),
            _ => {}
        }
    }
    if !sound {
        return None;
    }
    if title.is_empty() {
        title = file
            .rsplit_once('.')
            .map_or(&*file, |(name, _)| name)
            .to_string();
    }
    let chat = chats.id_of(&message.peer_id);
    let in_chat = chats.known.get(&chat).is_some_and(|chat| chat.protected);
    // With the file's own number: that of the message alone may be another
    // song's, in another account or after it was edited.
    let name = format!("{chat}/{}/{}", message.id, document.id);
    Some(Found {
        song: Song {
            key: Key {
                source: NAME.to_string(),
                song: name,
            },
            title,
            artist,
            seconds,
            size: document.size.max(0) as u64,
            kind: kind(&file, &document.mime_type),
        },
        message: message.id,
        date: message.date,
        chat,
        // What deletes itself is not to be kept either.
        protected: message.noforwards || in_chat || media.ttl_seconds.is_some(),
        document: document.clone(),
    })
}

/// The chat, the message and the file that a song's name stands for.
pub fn parts(song: &str) -> Option<(&str, i32, i64)> {
    let mut parts = song.split('/');
    let found = (
        parts.next()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    );
    parts.next().is_none().then_some(found)
}

/// The tiny picture that comes with a message, as a JPEG. Telegram leaves out
/// the start, which is the same for all of them but for the size
/// (https://core.telegram.org/api/files#stripped-thumbnails).
pub fn tiny(document: &tl::types::Document) -> Option<Vec<u8>> {
    let mut sizes = document.thumbs.iter().flatten();
    let bytes = sizes.find_map(|size| match size {
        PhotoSize::PhotoStrippedSize(p) => Some(&p.bytes),
        _ => None,
    })?;
    let [1, height, width, ref picture @ ..] = bytes[..] else {
        return None;
    };
    const START: &[u8] = include_bytes!("start.jpg");
    let mut jpeg = START.to_vec();
    jpeg[164] = height;
    jpeg[166] = width;
    jpeg.extend_from_slice(picture);
    jpeg.extend_from_slice(&[0xff, 0xd9]);
    Some(jpeg)
}

/// The name of the largest picture that can be fetched of a song.
pub fn largest(document: &tl::types::Document) -> Option<String> {
    let sizes = document.thumbs.iter().flatten();
    let sizes = sizes.filter_map(|size| match size {
        PhotoSize::Size(p) => Some((p.w, &p.r#type)),
        PhotoSize::Progressive(p) => Some((p.w, &p.r#type)),
        _ => None,
    });
    sizes
        .max_by_key(|(width, _)| *width)
        .map(|(_, name)| name.clone())
}
