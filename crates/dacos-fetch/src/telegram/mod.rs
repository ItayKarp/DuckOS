//! Telegram as a source of songs: the listener's own account, signed in to
//! on the player (docs/add-music-plan.md §3 to §8).
//!
//! * [`line`]: a connection. The lower part of the library grammers says how
//!   things are put and encrypts them; it needs no async runtime.
//! * [`session`]: the keys of the account, and where they are kept.
//! * [`client`]: asking at the right data centre.
//! * [`read`]: the chats and songs in Telegram's answers.
//! * [`source`]: the bytes of a song, for the queue.
//! * [`desk`]: signing in, the chats and their songs, for the pages.
//!
//! Nothing here writes, sends, joins or marks as read. No name of a chat or
//! song, and nothing that was typed, is logged.

pub mod client;
pub mod desk;
pub mod line;
pub mod read;
#[cfg(test)]
mod script;
pub mod session;
pub mod source;
#[cfg(test)]
mod tests;

use crate::source::Trouble;
use line::Error;

/// Its name in the queue and in `added.tsv`.
pub const NAME: &str = "telegram";

/// What an error is to the queue.
fn trouble(why: &Error) -> Trouble {
    if let Some(seconds) = why.wait_s() {
        return Trouble::Wait(seconds);
    }
    match why {
        Error::Net(why) => {
            println!("  telegram: {why}");
            Trouble::NoAnswer
        }
        Error::NoKey => Trouble::NoAnswer,
        Error::SignedOut => Trouble::SignedOut,
        Error::Said(word) => {
            println!("  telegram: {word}");
            let forbidden = ["CHAT_FORWARDS_RESTRICTED"];
            let trouble = ["INTERNAL", "RPC_CALL_FAIL", "Timeout", "TIMEOUT"];
            if forbidden.iter().any(|w| word.starts_with(w)) {
                Trouble::Protected
            } else if trouble.iter().any(|w| word.contains(w)) {
                Trouble::NoAnswer
            } else {
                Trouble::Gone
            }
        }
    }
}
