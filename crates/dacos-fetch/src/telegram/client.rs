//! Asking Telegram things: at the data centre they are to be asked at, on
//! connections that are made as they are needed.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use grammers_tl_types as tl;
use tl::{Deserializable, RemoteCall};

use super::line::{AuthKey, Dial, Error, Line};
use super::session::Session;

/// What Telegram knows DACOS by. The owner of DACOS registered it, and it is
/// put in when the program is built; it is not in the repository.
#[derive(Clone)]
pub struct Api {
    pub id: i32,
    pub hash: String,
}

impl Api {
    /// `None` in a program that was built without it, which has no Telegram.
    pub fn built_in() -> Option<Api> {
        let id = option_env!("TELEGRAM_API_ID")?.trim().parse().ok()?;
        let hash = option_env!("TELEGRAM_API_HASH")?.trim();
        (!hash.is_empty()).then(|| Api {
            id,
            hash: hash.to_string(),
        })
    }
}

/// A connection that was silent for so long is not used again: Telegram may
/// have closed it, or another network may have come.
const STALE: Duration = Duration::from_secs(45);

struct Open {
    line: Box<dyn Line>,
    used: Instant,
}

/// Each thread has its own, over the same session.
pub struct Client {
    dial: Arc<dyn Dial>,
    pub api: Arc<Api>,
    pub session: Arc<Session>,
    lines: BTreeMap<i32, Open>,
    /// The data centre that has the covers.
    pub covers_at: Option<i32>,
}

/// These say that the key opens nothing any more, the account signed out on
/// the phone, for one.
fn ended(why: &Error) -> bool {
    const WORDS: [&str; 6] = [
        "AUTH_KEY_",
        "SESSION_REVOKED",
        "SESSION_EXPIRED",
        "USER_DEACTIVATED",
        "ACTIVE_USER_REQUIRED",
        "SESSION_CLOSED",
    ];
    *why == Error::NoKey || WORDS.iter().any(|word| why.is(word))
}

impl Client {
    pub fn new(dial: Arc<dyn Dial>, api: Arc<Api>, session: Arc<Session>) -> Client {
        Client {
            dial,
            api,
            session,
            lines: BTreeMap::new(),
            covers_at: None,
        }
    }

    /// Lets go of all connections.
    pub fn rest(&mut self) {
        self.lines.clear();
    }

    pub fn home(&self) -> Result<i32, Error> {
        self.session.home().ok_or(Error::SignedOut)
    }

    /// A connection of its own, which has said who it is.
    pub fn open(&mut self, centre: i32, key: Option<AuthKey>) -> Result<Box<dyn Line>, Error> {
        let to = self.session.address(centre);
        let to = to.ok_or_else(|| Error::net("a data centre nobody has heard of"))?;
        let mut line = self.dial.open(to, key)?;
        let query = tl::functions::InitConnection {
            api_id: self.api.id,
            // What the phone lists it as, under Devices.
            device_model: "TempoTec V1".into(),
            system_version: "DACOS".into(),
            app_version: env!("CARGO_PKG_VERSION").into(),
            system_lang_code: "en".into(),
            lang_pack: String::new(),
            lang_code: "en".into(),
            proxy: None,
            params: None,
            query: tl::functions::help::GetConfig {},
        };
        let hello = tl::functions::InvokeWithLayer {
            layer: tl::LAYER,
            query,
        };
        let tl::enums::Config::Config(config) = ask(line.as_mut(), &hello)?;
        for tl::enums::DcOption::Option(o) in &config.dc_options {
            let other = o.ipv6 || o.cdn || o.media_only || o.tcpo_only || o.secret.is_some();
            let to = format!("{}:{}", o.ip_address, o.port).parse();
            if let (false, Ok(to)) = (other, to) {
                self.session.learn_address(o.id, to);
            }
        }
        let covers = Some(config.webfile_dc_id);
        self.covers_at = covers.filter(|&at| self.session.address(at).is_some());
        Ok(line)
    }

    /// Goes on with a connection that was opened for signing in.
    pub fn take_over(&mut self, centre: i32, line: Box<dyn Line>) {
        let used = Instant::now();
        self.lines.insert(centre, Open { line, used });
    }

    /// Has a connection to a data centre, with the account known there. Says
    /// whether it is a new one.
    fn reach(&mut self, centre: i32) -> Result<bool, Error> {
        let home = self.home()?;
        if self
            .lines
            .get(&centre)
            .is_some_and(|l| l.used.elapsed() < STALE)
        {
            return Ok(false);
        }
        self.lines.remove(&centre);
        let known = self.session.key(centre);
        let mut line = self.open(centre, known)?;
        if known.is_none() {
            // The account has to be introduced there.
            let export = tl::functions::auth::ExportAuthorization { dc_id: centre };
            let tl::enums::auth::ExportedAuthorization::Authorization(pass) =
                self.call(home, &export)?;
            let import = tl::functions::auth::ImportAuthorization {
                id: pass.id,
                bytes: pass.bytes,
            };
            ask(line.as_mut(), &import)?;
            self.session.learn_key(centre, line.key());
        }
        self.take_over(centre, line);
        Ok(true)
    }

    /// Sends a request without waiting for the answer.
    pub fn send<R: RemoteCall>(&mut self, centre: i32, request: &R) -> Result<u64, Error> {
        let done = self.reach(centre).and_then(|_| {
            let open = self.lines.get_mut(&centre).expect("it was reached");
            open.used = Instant::now();
            open.line.send(request.to_bytes())
        });
        done.map_err(|why| self.failed(centre, why))
    }

    pub fn wait<R: RemoteCall>(&mut self, centre: i32, ticket: u64) -> Result<R::Return, Error> {
        let Some(open) = self.lines.get_mut(&centre) else {
            return Err(Error::net("the connection is gone"));
        };
        let answer = open.line.wait(ticket);
        open.used = Instant::now();
        let answer = answer.map_err(|why| self.failed(centre, why))?;
        R::Return::from_bytes(&answer).map_err(Error::net)
    }

    /// Sees to what an error says of the connection and the account.
    fn failed(&mut self, centre: i32, why: Error) -> Error {
        if why == Error::SignedOut {
            return why;
        }
        if ended(&why) {
            self.lines.remove(&centre);
            if self.session.home() == Some(centre) {
                // Not on one word alone: "no such key" is also said by a
                // data centre in trouble.
                if why != Error::NoKey {
                    println!("  telegram: signed out from elsewhere");
                    self.session.end();
                    self.rest();
                    return Error::SignedOut;
                }
            } else {
                // Only this one has forgotten: it is introduced again.
                self.session.forget_key(centre);
                return Error::NoKey;
            }
        }
        if matches!(why, Error::Net(_)) {
            self.lines.remove(&centre);
        }
        why
    }

    /// Asks, and waits for the answer. If the connection turns out to be
    /// dead it is asked once more on a new one, so only what may be asked
    /// twice is asked this way.
    pub fn call<R: RemoteCall>(&mut self, centre: i32, request: &R) -> Result<R::Return, Error> {
        for last in [false, true] {
            let fresh = !self.lines.contains_key(&centre);
            let answer = self
                .send(centre, request)
                .and_then(|ticket| self.wait::<R>(centre, ticket));
            match answer {
                Err(Error::NoKey) if last && self.session.home() == Some(centre) => {
                    // Twice, on two connections.
                    println!("  telegram: the key is not known any more");
                    self.session.end();
                    self.rest();
                    return Err(Error::SignedOut);
                }
                Err(Error::NoKey) if !last => {}
                Err(Error::Net(_)) if !last && !fresh => {}
                other => return other,
            }
        }
        unreachable!("the second answer is given back")
    }

    /// Tells Telegram of accounts that were signed out here.
    pub fn see_off(&mut self) -> Result<(), Error> {
        while let Some((centre, key)) = self.session.leaving() {
            let mut line = self.open(centre, Some(key));
            let done = match &mut line {
                Ok(line) => ask(line.as_mut(), &tl::functions::auth::LogOut {}).map(drop),
                Err(why) => Err(why.clone()),
            };
            match done {
                Err(why @ Error::Net(_)) => return Err(why),
                // Or it had ended already.
                _ => self.session.left((centre, key)),
            }
        }
        Ok(())
    }
}

/// Asks on this connection.
pub fn ask<R: RemoteCall>(line: &mut dyn Line, request: &R) -> Result<R::Return, Error> {
    let ticket = line.send(request.to_bytes())?;
    let answer = line.wait(ticket)?;
    R::Return::from_bytes(&answer).map_err(Error::net)
}
