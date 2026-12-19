//! The D-Bus wire format: values, messages, and cutting a byte stream into
//! messages. Little-endian only, which is what this side sends and what a
//! daemon on the same little-endian machine answers with.
//!
//! Everything read from the socket is checked for length before it is
//! used; a message that does not parse is an error, never a panic.

use std::fmt;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    /// The other side sent something that is not D-Bus as this code knows it.
    Protocol(String),
    /// The call was answered with an error.
    Remote {
        name: String,
        message: String,
    },
    /// No answer in the time allowed.
    Timeout,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Protocol(what) => write!(f, "{what}"),
            Error::Remote { name, message } if message.is_empty() => write!(f, "{name}"),
            Error::Remote { name, message } => write!(f, "{message} ({name})"),
            Error::Timeout => write!(f, "no answer in time"),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

fn bad<T>(what: impl Into<String>) -> Result<T> {
    Err(Error::Protocol(what.into()))
}

/// The largest message accepted. The bus allows far more; nothing BlueZ
/// says comes near this, and the player has little memory to be asked for.
pub const MAX_MESSAGE: usize = 1 << 20;
/// How deeply containers may nest (the specification's own limit is 64).
const MAX_DEPTH: usize = 32;

pub const CALL: u8 = 1;
pub const RETURN: u8 = 2;
pub const ERROR: u8 = 3;
pub const SIGNAL: u8 = 4;

/// One D-Bus value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    U8(u8),
    Bool(bool),
    I16(i16),
    U16(u16),
    I32(i32),
    U32(u32),
    I64(i64),
    U64(u64),
    F64(f64),
    Str(String),
    Path(String),
    Sig(String),
    /// An index into the file descriptors sent with the message.
    Fd(u32),
    /// The element's signature, then the elements. A dictionary is an
    /// array of [`Value::Entry`].
    Array(String, Vec<Value>),
    Struct(Vec<Value>),
    Entry(Box<Value>, Box<Value>),
    Variant(Box<Value>),
}

impl Value {
    pub fn signature(&self) -> String {
        match self {
            Value::U8(_) => "y".into(),
            Value::Bool(_) => "b".into(),
            Value::I16(_) => "n".into(),
            Value::U16(_) => "q".into(),
            Value::I32(_) => "i".into(),
            Value::U32(_) => "u".into(),
            Value::I64(_) => "x".into(),
            Value::U64(_) => "t".into(),
            Value::F64(_) => "d".into(),
            Value::Str(_) => "s".into(),
            Value::Path(_) => "o".into(),
            Value::Sig(_) => "g".into(),
            Value::Fd(_) => "h".into(),
            Value::Array(element, _) => format!("a{element}"),
            Value::Struct(items) => {
                let inner: String = items.iter().map(Value::signature).collect();
                format!("({inner})")
            }
            Value::Entry(key, value) => format!("{{{}{}}}", key.signature(), value.signature()),
            Value::Variant(_) => "v".into(),
        }
    }

    /// A dictionary of string keys to variants (`a{sv}`), the shape of
    /// every property list.
    pub fn properties(entries: Vec<(&str, Value)>) -> Value {
        Value::Array(
            "{sv}".into(),
            entries
                .into_iter()
                .map(|(key, value)| {
                    Value::Entry(
                        Box::new(Value::Str(key.into())),
                        Box::new(Value::Variant(Box::new(value))),
                    )
                })
                .collect(),
        )
    }

    /// The value inside any variants around it.
    pub fn plain(&self) -> &Value {
        let mut value = self;
        while let Value::Variant(inner) = value {
            value = inner;
        }
        value
    }

    /// A string, object path or signature.
    pub fn as_str(&self) -> Option<&str> {
        match self.plain() {
            Value::Str(s) | Value::Path(s) | Value::Sig(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self.plain() {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_u32(&self) -> Option<u32> {
        match self.plain() {
            Value::U32(n) => Some(*n),
            _ => None,
        }
    }

    /// The elements of an array or the fields of a struct; nothing for
    /// anything else.
    pub fn items(&self) -> &[Value] {
        match self.plain() {
            Value::Array(_, items) | Value::Struct(items) => items,
            _ => &[],
        }
    }

    /// The entries of a dictionary.
    pub fn entries(&self) -> impl Iterator<Item = (&Value, &Value)> {
        self.items().iter().filter_map(|item| match item {
            Value::Entry(key, value) => Some((&**key, &**value)),
            _ => None,
        })
    }

    /// What a dictionary holds under a string key.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.entries()
            .find(|(k, _)| k.as_str() == Some(key))
            .map(|(_, value)| value)
    }
}

/// What a type is aligned to, from the first character of its signature.
fn alignment(code: u8) -> usize {
    match code {
        b'y' | b'g' | b'v' => 1,
        b'n' | b'q' => 2,
        b'x' | b't' | b'd' | b'(' | b'{' => 8,
        _ => 4,
    }
}

fn pad(buf: &mut Vec<u8>, to: usize) {
    while !buf.len().is_multiple_of(to) {
        buf.push(0);
    }
}

/// Appends a value. Alignment is counted from the start of `buf`, which is
/// right for a body on its own and for a header, both of which start on a
/// multiple of eight.
fn put(buf: &mut Vec<u8>, value: &Value) {
    match value {
        Value::U8(x) => buf.push(*x),
        Value::Bool(x) => {
            pad(buf, 4);
            buf.extend(u32::from(*x).to_le_bytes());
        }
        Value::I16(x) => {
            pad(buf, 2);
            buf.extend(x.to_le_bytes());
        }
        Value::U16(x) => {
            pad(buf, 2);
            buf.extend(x.to_le_bytes());
        }
        Value::I32(x) => {
            pad(buf, 4);
            buf.extend(x.to_le_bytes());
        }
        Value::U32(x) | Value::Fd(x) => {
            pad(buf, 4);
            buf.extend(x.to_le_bytes());
        }
        Value::I64(x) => {
            pad(buf, 8);
            buf.extend(x.to_le_bytes());
        }
        Value::U64(x) => {
            pad(buf, 8);
            buf.extend(x.to_le_bytes());
        }
        Value::F64(x) => {
            pad(buf, 8);
            buf.extend(x.to_le_bytes());
        }
        Value::Str(s) | Value::Path(s) => {
            pad(buf, 4);
            buf.extend((s.len() as u32).to_le_bytes());
            buf.extend(s.as_bytes());
            buf.push(0);
        }
        Value::Sig(s) => {
            buf.push(s.len() as u8);
            buf.extend(s.as_bytes());
            buf.push(0);
        }
        Value::Array(element, items) => {
            pad(buf, 4);
            let length_at = buf.len();
            buf.extend([0; 4]);
            // The padding before the first element is not part of the length.
            pad(
                buf,
                alignment(element.as_bytes().first().copied().unwrap_or(b'y')),
            );
            let start = buf.len();
            for item in items {
                put(buf, item);
            }
            let length = (buf.len() - start) as u32;
            buf[length_at..length_at + 4].copy_from_slice(&length.to_le_bytes());
        }
        Value::Struct(items) => {
            pad(buf, 8);
            for item in items {
                put(buf, item);
            }
        }
        Value::Entry(key, value) => {
            pad(buf, 8);
            put(buf, key);
            put(buf, value);
        }
        Value::Variant(inner) => {
            put(buf, &Value::Sig(inner.signature()));
            put(buf, inner);
        }
    }
}

/// Where the single complete type that starts at `at` ends.
fn type_end(sig: &[u8], at: usize, depth: usize) -> Result<usize> {
    if depth > MAX_DEPTH {
        return bad("a signature nested too deeply");
    }
    match sig.get(at) {
        None => bad("a signature that stops short"),
        Some(b'a') => type_end(sig, at + 1, depth + 1),
        Some(b'(') => {
            let mut at = at + 1;
            while sig.get(at) != Some(&b')') {
                at = type_end(sig, at, depth + 1)?;
            }
            Ok(at + 1)
        }
        Some(b'{') => {
            let key = type_end(sig, at + 1, depth + 1)?;
            let value = type_end(sig, key, depth + 1)?;
            if sig.get(value) != Some(&b'}') {
                return bad("a dictionary entry that is not a key and a value");
            }
            Ok(value + 1)
        }
        Some(c) if b"ybnqiuxtdsogvh".contains(c) => Ok(at + 1),
        Some(c) => bad(format!("unknown type '{}' in a signature", *c as char)),
    }
}

struct Reader<'a> {
    buf: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn align(&mut self, to: usize) -> Result<()> {
        let at = self.at.div_ceil(to) * to;
        if at > self.buf.len() {
            return bad("a message that stops short");
        }
        self.at = at;
        Ok(())
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.at.checked_add(n).filter(|&end| end <= self.buf.len());
        let Some(end) = end else {
            return bad("a message that stops short");
        };
        let bytes = &self.buf[self.at..end];
        self.at = end;
        Ok(bytes)
    }

    fn fixed<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.align(N)?;
        Ok(self.take(N)?.try_into().expect("N bytes were taken"))
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.fixed()?))
    }

    /// Text, with its closing zero. Names that are not UTF-8 are shown as
    /// far as they can be rather than taking the connection down.
    fn text(&mut self, length: usize) -> Result<String> {
        let bytes = self.take(length)?;
        if self.take(1)? != [0] {
            return bad("a string without its closing zero");
        }
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }

    /// The single complete type at `sig[*at..]`; `*at` is moved past it.
    fn value(&mut self, sig: &[u8], at: &mut usize, depth: usize) -> Result<Value> {
        if depth > MAX_DEPTH {
            return bad("a value nested too deeply");
        }
        let Some(&code) = sig.get(*at) else {
            return bad("a signature that stops short");
        };
        *at += 1;
        Ok(match code {
            b'y' => Value::U8(self.take(1)?[0]),
            b'b' => Value::Bool(self.u32()? != 0),
            b'n' => Value::I16(i16::from_le_bytes(self.fixed()?)),
            b'q' => Value::U16(u16::from_le_bytes(self.fixed()?)),
            b'i' => Value::I32(i32::from_le_bytes(self.fixed()?)),
            b'u' => Value::U32(self.u32()?),
            b'h' => Value::Fd(self.u32()?),
            b'x' => Value::I64(i64::from_le_bytes(self.fixed()?)),
            b't' => Value::U64(u64::from_le_bytes(self.fixed()?)),
            b'd' => Value::F64(f64::from_le_bytes(self.fixed()?)),
            b's' | b'o' => {
                let length = self.u32()? as usize;
                let text = self.text(length)?;
                if code == b's' {
                    Value::Str(text)
                } else {
                    Value::Path(text)
                }
            }
            b'g' => {
                let length = self.take(1)?[0] as usize;
                Value::Sig(self.text(length)?)
            }
            b'a' => {
                let element_end = type_end(sig, *at, depth + 1)?;
                let element = &sig[*at..element_end];
                *at = element_end;
                let length = self.u32()? as usize;
                self.align(alignment(element[0]))?;
                let end = self.at.checked_add(length).filter(|&e| e <= self.buf.len());
                let Some(end) = end else {
                    return bad("an array longer than its message");
                };
                let mut items = Vec::new();
                while self.at < end {
                    let before = self.at;
                    items.push(self.value(element, &mut 0, depth + 1)?);
                    if self.at == before {
                        return bad("an array element of no size");
                    }
                }
                if self.at != end {
                    return bad("an array whose elements overrun it");
                }
                Value::Array(String::from_utf8_lossy(element).into_owned(), items)
            }
            b'(' => {
                self.align(8)?;
                let mut items = Vec::new();
                while sig.get(*at) != Some(&b')') {
                    items.push(self.value(sig, at, depth + 1)?);
                }
                *at += 1;
                Value::Struct(items)
            }
            b'{' => {
                self.align(8)?;
                let key = self.value(sig, at, depth + 1)?;
                let value = self.value(sig, at, depth + 1)?;
                if sig.get(*at) != Some(&b'}') {
                    return bad("a dictionary entry that is not a key and a value");
                }
                *at += 1;
                Value::Entry(Box::new(key), Box::new(value))
            }
            b'v' => {
                let length = self.take(1)?[0] as usize;
                let inner = self.text(length)?;
                let inner = inner.as_bytes();
                if type_end(inner, 0, depth + 1)? != inner.len() {
                    return bad("a variant holding more than one value");
                }
                Value::Variant(Box::new(self.value(inner, &mut 0, depth + 1)?))
            }
            other => return bad(format!("unknown type '{}'", other as char)),
        })
    }
}

/// One message: a method call, its answer, an error or a signal.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Message {
    pub kind: u8,
    pub flags: u8,
    pub serial: u32,
    pub path: Option<String>,
    pub interface: Option<String>,
    pub member: Option<String>,
    /// The error's name, on an error.
    pub error: Option<String>,
    /// The serial of the call this answers.
    pub reply_to: Option<u32>,
    pub destination: Option<String>,
    pub sender: Option<String>,
    /// How many file descriptors travel with the message, beside its bytes.
    pub fds: u32,
    pub body: Vec<Value>,
}

impl Message {
    pub fn call(destination: &str, path: &str, interface: &str, member: &str) -> Message {
        Message {
            kind: CALL,
            path: Some(path.into()),
            interface: Some(interface.into()),
            member: Some(member.into()),
            destination: Some(destination.into()),
            ..Message::default()
        }
    }

    /// The answer to `call`, to be filled in by a daemon (the tests' one).
    pub fn reply(call: &Message) -> Message {
        Message {
            kind: RETURN,
            reply_to: Some(call.serial),
            destination: call.sender.clone(),
            ..Message::default()
        }
    }

    pub fn error_reply(call: &Message, name: &str, message: &str) -> Message {
        Message {
            kind: ERROR,
            error: Some(name.into()),
            body: vec![Value::Str(message.into())],
            ..Message::reply(call)
        }
    }

    pub fn arg(mut self, value: Value) -> Message {
        self.body.push(value);
        self
    }

    /// What an error says, if it says anything.
    pub fn text(&self) -> &str {
        self.body.first().and_then(Value::as_str).unwrap_or("")
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut body = Vec::new();
        for value in &self.body {
            put(&mut body, value);
        }
        let signature: String = self.body.iter().map(Value::signature).collect();

        let field = |code: u8, value: Value| {
            Value::Struct(vec![Value::U8(code), Value::Variant(Box::new(value))])
        };
        let text = |code: u8, value: &Option<String>| {
            value.as_ref().map(|v| field(code, Value::Str(v.clone())))
        };
        let fields: Vec<Value> = [
            self.path.as_ref().map(|v| field(1, Value::Path(v.clone()))),
            text(2, &self.interface),
            text(3, &self.member),
            text(4, &self.error),
            self.reply_to.map(|v| field(5, Value::U32(v))),
            text(6, &self.destination),
            text(7, &self.sender),
            (!signature.is_empty()).then(|| field(8, Value::Sig(signature))),
            (self.fds > 0).then(|| field(9, Value::U32(self.fds))),
        ]
        .into_iter()
        .flatten()
        .collect();

        let mut out = vec![b'l', self.kind, self.flags, 1];
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(self.serial.to_le_bytes());
        put(&mut out, &Value::Array("(yv)".into(), fields));
        pad(&mut out, 8);
        out.extend(body);
        out
    }

    /// How long the message is whose first sixteen bytes these are.
    pub fn length(start: &[u8; 16]) -> Result<usize> {
        if start[0] != b'l' {
            return bad("a big-endian message, which this code does not read");
        }
        if start[3] != 1 {
            return bad(format!("D-Bus protocol version {}", start[3]));
        }
        let word = |at: usize| u32::from_le_bytes(start[at..at + 4].try_into().unwrap()) as usize;
        let (body, fields) = (word(4), word(12));
        if body > MAX_MESSAGE || fields > MAX_MESSAGE {
            return bad("a message larger than this code accepts");
        }
        let total = 16 + fields.div_ceil(8) * 8 + body;
        if total > MAX_MESSAGE {
            return bad("a message larger than this code accepts");
        }
        Ok(total)
    }

    /// Reads one whole message.
    pub fn decode(bytes: &[u8]) -> Result<Message> {
        let Some(start) = bytes.first_chunk::<16>() else {
            return bad("a message shorter than its header");
        };
        if Message::length(start)? != bytes.len() {
            return bad("a message of the wrong length");
        }
        let body_length = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        let mut message = Message {
            kind: bytes[1],
            flags: bytes[2],
            serial: u32::from_le_bytes(bytes[8..12].try_into().unwrap()),
            ..Message::default()
        };
        let mut reader = Reader { buf: bytes, at: 12 };
        let fields = reader.value(b"a(yv)", &mut 0, 0)?;
        let mut signature = String::new();
        for field in fields.items() {
            let [Value::U8(code), value] = field.items() else {
                return bad("a header field that is not a code and a value");
            };
            let text = || value.as_str().map(str::to_owned);
            match code {
                1 => message.path = text(),
                2 => message.interface = text(),
                3 => message.member = text(),
                4 => message.error = text(),
                5 => message.reply_to = value.as_u32(),
                6 => message.destination = text(),
                7 => message.sender = text(),
                8 => signature = text().unwrap_or_default(),
                9 => message.fds = value.as_u32().unwrap_or(0),
                // Anything newer.
                _ => {}
            }
        }
        reader.align(8)?;
        if bytes.len() - reader.at != body_length {
            return bad("a message of the wrong length");
        }
        let mut body = Reader {
            buf: &bytes[reader.at..],
            at: 0,
        };
        let signature = signature.as_bytes();
        let mut at = 0;
        while at < signature.len() {
            message.body.push(body.value(signature, &mut at, 0)?);
        }
        Ok(message)
    }
}

/// Cuts a stream of bytes into messages.
#[derive(Debug, Default)]
pub struct Framer {
    buf: Vec<u8>,
}

impl Framer {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// The next whole message, if all of it has arrived.
    pub fn pop(&mut self) -> Result<Option<Message>> {
        let Some(start) = self.buf.first_chunk::<16>() else {
            return Ok(None);
        };
        let length = Message::length(start)?;
        if self.buf.len() < length {
            return Ok(None);
        }
        let message = Message::decode(&self.buf[..length])?;
        self.buf.drain(..length);
        Ok(Some(message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(message: &Message) -> Message {
        Message::decode(&message.encode()).unwrap()
    }

    #[test]
    fn the_hello_call_is_the_bytes_every_bus_expects() {
        let mut hello = Message::call(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "Hello",
        );
        hello.serial = 1;
        let bytes = hello.encode();
        // Little-endian, a method call, no flags, protocol 1; no body;
        // serial 1; 109 bytes of header fields ('m', as in every capture
        // of a connection starting), padded to 128.
        assert_eq!(&bytes[..16], b"l\x01\x00\x01\0\0\0\0\x01\0\0\0m\0\0\0");
        assert_eq!(bytes.len(), 128);
        // The first field: code 1 (path), a variant of type "o", 21 long.
        assert_eq!(&bytes[16..24], &[1, 1, b'o', 0, 21, 0, 0, 0]);
        assert_eq!(&bytes[24..45], b"/org/freedesktop/DBus");
        // Fields start on multiples of eight; the gaps are zeros.
        assert_eq!(&bytes[45..52], &[0, 0, 0, 2, 1, b's', 0]);
        assert_eq!(&bytes[125..], &[0, 0, 0]);
        assert_eq!(round_trip(&hello), hello);
    }

    #[test]
    fn every_type_survives_a_round_trip() {
        let everything = vec![
            Value::U8(7),
            Value::Bool(true),
            Value::I16(-2),
            Value::U16(65_000),
            Value::I32(-70_000),
            Value::U32(4_000_000_000),
            Value::I64(-5),
            Value::U64(u64::MAX),
            Value::F64(0.5),
            Value::Str("אוזניות".into()),
            Value::Path("/org/bluez/hci0".into()),
            Value::Sig("a{sv}".into()),
            Value::Array("s".into(), vec![]),
            Value::Array("x".into(), vec![Value::I64(1), Value::I64(2)]),
            Value::Struct(vec![Value::U8(1), Value::U64(2), Value::Str("x".into())]),
            Value::properties(vec![
                ("Powered", Value::Bool(false)),
                ("Class", Value::U32(0x240404)),
                (
                    "UUIDs",
                    Value::Array("s".into(), vec![Value::Str("110b".into())]),
                ),
                ("RSSI", Value::I16(-60)),
            ]),
            Value::Variant(Box::new(Value::Variant(Box::new(Value::U8(1))))),
        ];
        // At every offset, so every alignment is met from every position.
        for lead in 0..8 {
            let mut message = Message::call("a.b", "/a", "a.b", "C");
            message.serial = 9;
            for _ in 0..lead {
                message.body.push(Value::U8(0xff));
            }
            message.body.extend(everything.iter().cloned());
            assert_eq!(round_trip(&message), message, "with {lead} bytes before");
        }
    }

    #[test]
    fn a_property_list_is_read_by_name() {
        let list = Value::properties(vec![
            ("Alias", Value::Str("Kitchen".into())),
            ("Paired", Value::Bool(true)),
        ]);
        assert_eq!(list.signature(), "a{sv}");
        assert_eq!(list.get("Alias").and_then(Value::as_str), Some("Kitchen"));
        assert_eq!(list.get("Paired").and_then(Value::as_bool), Some(true));
        assert!(list.get("Connected").is_none());
        assert_eq!(list.get("Alias").and_then(Value::as_bool), None);
    }

    #[test]
    fn a_reply_and_an_error_carry_who_they_answer() {
        let mut call = Message::call(
            "org.bluez",
            "/org/bluez/hci0/dev_1",
            "org.bluez.Device1",
            "Connect",
        );
        call.serial = 41;
        call.sender = Some(":1.7".into());
        let ok = round_trip(&Message::reply(&call));
        assert_eq!((ok.kind, ok.reply_to), (RETURN, Some(41)));
        assert_eq!(ok.destination.as_deref(), Some(":1.7"));
        let failed = round_trip(&Message::error_reply(
            &call,
            "org.bluez.Error.Failed",
            "Host is down",
        ));
        assert_eq!(failed.kind, ERROR);
        assert_eq!(failed.error.as_deref(), Some("org.bluez.Error.Failed"));
        assert_eq!(failed.text(), "Host is down");
    }

    #[test]
    fn damaged_messages_are_errors_not_panics() {
        let mut message =
            Message::call("org.bluez", "/", "org.freedesktop.DBus.ObjectManager", "X");
        message.serial = 3;
        message.body = vec![
            Value::properties(vec![("Name", Value::Str("Headphones".into()))]),
            Value::Array("(yv)".into(), vec![]),
            Value::Str("end".into()),
        ];
        let good = message.encode();
        assert!(Message::decode(&good).is_ok());
        // Cut short anywhere.
        for length in 0..good.len() {
            assert!(Message::decode(&good[..length]).is_err(), "cut at {length}");
        }
        // Any single byte changed: an error or some other message, never a
        // panic or a read past the end.
        for at in 0..good.len() {
            for change in [1u8, 0x80, 0xff] {
                let mut bytes = good.clone();
                bytes[at] ^= change;
                let _ = Message::decode(&bytes);
            }
        }
        // A length that promises more than is accepted.
        let mut huge = good.clone();
        huge[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Message::length(huge.first_chunk().unwrap()).is_err());
        // Big-endian is refused by name.
        let mut big = good.clone();
        big[0] = b'B';
        assert!(matches!(Message::decode(&big), Err(Error::Protocol(_))));
        // Nesting past the limit, in a variant's own signature.
        let deep = "a".repeat(40) + "y";
        assert!(type_end(deep.as_bytes(), 0, 0).is_err());
    }

    #[test]
    fn a_stream_is_cut_into_messages_however_it_arrives() {
        let mut first =
            Message::call("org.bluez", "/a", "x.Y", "One").arg(Value::Str("hello".into()));
        first.serial = 1;
        let mut second = Message::call("org.bluez", "/b", "x.Y", "Two");
        second.serial = 2;
        let stream: Vec<u8> = [first.encode(), second.encode()].concat();
        // Byte by byte.
        let mut framer = Framer::default();
        let mut got = Vec::new();
        for byte in &stream {
            framer.push(&[*byte]);
            while let Some(message) = framer.pop().unwrap() {
                got.push(message);
            }
        }
        assert_eq!(got, vec![first.clone(), second.clone()]);
        // All at once.
        let mut framer = Framer::default();
        framer.push(&stream);
        assert_eq!(framer.pop().unwrap(), Some(first));
        assert_eq!(framer.pop().unwrap(), Some(second));
        assert_eq!(framer.pop().unwrap(), None);
    }
}
