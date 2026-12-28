//! The one call made to RealtimeKit, on the system D-Bus.
//!
//! `org.freedesktop.RealtimeKit1.MakeThreadRealtime(thread, priority)`,
//! after its two limits are read. The few messages needed are written and
//! read here, blocking and with a short limit: the D-Bus crate already in
//! the build is asynchronous and would bring a runtime for this.
//!
//! Reference: <https://dbus.freedesktop.org/doc/dbus-specification.html>.

use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use super::sched;

const SERVICE: &str = "org.freedesktop.RealtimeKit1";
const OBJECT: &str = "/org/freedesktop/RealtimeKit1";

/// Longest wait for each answer.
const TIMEOUT: Duration = Duration::from_millis(500);

/// Longest answer read; those expected are far shorter.
const MAX_ANSWER: usize = 64 * 1024;

/// The limits RealtimeKit has by default, when it does not tell them.
const DEFAULT_LIMIT_USEC: u64 = 200_000;
const DEFAULT_MAX_PRIORITY: i32 = 20;

/// Give thread `thread` of this process a real-time priority of
/// `priority` at most.
pub(super) fn promote(thread: i32, priority: i32) -> io::Result<()> {
    let mut bus = Bus::connect(&address())?;
    let limit = match bus.property("RTTimeUSecMax") {
        Ok(Value::Int64(limit)) => u64::try_from(limit).unwrap_or(DEFAULT_LIMIT_USEC),
        Ok(_) => DEFAULT_LIMIT_USEC,
        Err(error) => return Err(error),
    };
    let most = match bus.property("MaxRealtimePriority") {
        Ok(Value::Int32(most)) => most,
        _ => DEFAULT_MAX_PRIORITY,
    };
    // Refused unless the process limits itself first.
    sched::limit_realtime(limit)?;
    let mut body = Vec::new();
    body.extend_from_slice(&u64::try_from(thread).unwrap_or(0).to_le_bytes());
    body.extend_from_slice(
        &u32::try_from(priority.min(most).max(1))
            .unwrap_or(1)
            .to_le_bytes(),
    );
    bus.call(SERVICE, OBJECT, SERVICE, "MakeThreadRealtime", "tu", &body)?;
    Ok(())
}

/// Where the system bus listens.
fn address() -> String {
    std::env::var("DBUS_SYSTEM_BUS_ADDRESS")
        .ok()
        .and_then(|address| socket_of(&address))
        .unwrap_or_else(|| "/run/dbus/system_bus_socket".into())
}

/// The socket of the first `unix:path=` address of a list.
fn socket_of(addresses: &str) -> Option<String> {
    addresses.split(';').find_map(|address| {
        address
            .strip_prefix("unix:")?
            .split(',')
            .find_map(|pair| pair.strip_prefix("path="))
            .map(str::to_owned)
    })
}

/// A number answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Value {
    Int32(i32),
    Int64(i64),
}

struct Bus {
    socket: UnixStream,
    serial: u32,
}

impl Bus {
    fn connect(path: &str) -> io::Result<Self> {
        let mut socket = UnixStream::connect(path)?;
        socket.set_read_timeout(Some(TIMEOUT))?;
        socket.set_write_timeout(Some(TIMEOUT))?;
        // The bus knows the user of the socket; the name is only said.
        let user = rustix::process::geteuid().as_raw().to_string();
        // In hexadecimal, where the digit d is 3d.
        let name: String = user.chars().flat_map(|digit| ['3', digit]).collect();
        socket.write_all(format!("\0AUTH EXTERNAL {name}\r\n").as_bytes())?;
        let mut answer = Vec::new();
        let mut byte = [0];
        while !answer.ends_with(b"\r\n") {
            socket.read_exact(&mut byte)?;
            answer.push(byte[0]);
            if answer.len() > 512 {
                return Err(ErrorKind::InvalidData.into());
            }
        }
        if !answer.starts_with(b"OK ") {
            return Err(ErrorKind::PermissionDenied.into());
        }
        socket.write_all(b"BEGIN\r\n")?;
        let mut bus = Self { socket, serial: 0 };
        let name = "org.freedesktop.DBus";
        bus.call(name, "/org/freedesktop/DBus", name, "Hello", "", &[])?;
        Ok(bus)
    }

    fn property(&mut self, name: &str) -> io::Result<Value> {
        let mut body = Vec::new();
        string(&mut body, SERVICE);
        string(&mut body, name);
        let answer = self.call(
            SERVICE,
            OBJECT,
            "org.freedesktop.DBus.Properties",
            "Get",
            "ss",
            &body,
        )?;
        variant(&answer).ok_or_else(|| ErrorKind::InvalidData.into())
    }

    /// Call a method and return the body of its answer.
    fn call(
        &mut self,
        destination: &str,
        path: &str,
        interface: &str,
        member: &str,
        signature: &str,
        body: &[u8],
    ) -> io::Result<Vec<u8>> {
        self.serial += 1;
        let message = method_call(
            self.serial,
            [destination, path, interface, member, signature],
            body,
        );
        self.socket.write_all(&message)?;
        // Signals of the bus may come first; an answer comes soon after.
        for _ in 0..32 {
            let answer = self.read()?;
            if answer.reply_to != Some(self.serial) {
                continue;
            }
            return match answer.kind {
                METHOD_RETURN => Ok(answer.body),
                _ => Err(io::Error::other(format!("{member} was refused"))),
            };
        }
        Err(ErrorKind::TimedOut.into())
    }

    fn read(&mut self) -> io::Result<Answer> {
        let mut head = [0; 16];
        self.socket.read_exact(&mut head)?;
        let invalid = || io::Error::from(ErrorKind::InvalidData);
        let word =
            |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        // The bus answers in the byte order it is spoken to.
        if head[0] != b'l' {
            return Err(invalid());
        }
        let body = usize::try_from(word(4)).map_err(|_| invalid())?;
        let fields = usize::try_from(word(12)).map_err(|_| invalid())?;
        if body > MAX_ANSWER || fields > MAX_ANSWER {
            return Err(invalid());
        }
        let mut rest = vec![0; fields.next_multiple_of(8) + body];
        self.socket.read_exact(&mut rest)?;
        let reply_to = reply_serial(&rest[..fields]);
        Ok(Answer {
            kind: head[1],
            reply_to,
            body: rest.split_off(fields.next_multiple_of(8)),
        })
    }
}

const METHOD_CALL: u8 = 1;
const METHOD_RETURN: u8 = 2;

struct Answer {
    kind: u8,
    reply_to: Option<u32>,
    body: Vec<u8>,
}

fn pad(bytes: &mut Vec<u8>, to: usize) {
    bytes.resize(bytes.len().next_multiple_of(to), 0);
}

fn string(bytes: &mut Vec<u8>, text: &str) {
    pad(bytes, 4);
    bytes.extend_from_slice(&u32::try_from(text.len()).unwrap_or(0).to_le_bytes());
    bytes.extend_from_slice(text.as_bytes());
    bytes.push(0);
}

/// A method call to `[destination, path, interface, member]` with a body
/// of the signature that follows them.
fn method_call(serial: u32, names: [&str; 5], body: &[u8]) -> Vec<u8> {
    let [destination, path, interface, member, signature] = names;
    // Fields start at byte 16, a multiple of 8, so they are aligned alone.
    let mut fields = Vec::new();
    for (code, kind, text) in [
        (1, b'o', path),
        (2, b's', interface),
        (3, b's', member),
        (6, b's', destination),
    ] {
        pad(&mut fields, 8);
        fields.extend_from_slice(&[code, 1, kind, 0]);
        string(&mut fields, text);
    }
    if !signature.is_empty() {
        pad(&mut fields, 8);
        fields.extend_from_slice(&[8, 1, b'g', 0]);
        fields.push(u8::try_from(signature.len()).unwrap_or(0));
        fields.extend_from_slice(signature.as_bytes());
        fields.push(0);
    }
    let mut message = vec![b'l', METHOD_CALL, 0, 1];
    for word in [body.len(), serial as usize, fields.len()] {
        message.extend_from_slice(&u32::try_from(word).unwrap_or(0).to_le_bytes());
    }
    message.extend_from_slice(&fields);
    pad(&mut message, 8);
    message.extend_from_slice(body);
    message
}

/// The number of the call a message answers, among its header fields.
fn reply_serial(fields: &[u8]) -> Option<u32> {
    let mut at = 0_usize;
    loop {
        at = at.next_multiple_of(8);
        let code = *fields.get(at)?;
        // The signature of the value: its length, itself, and a zero.
        if *fields.get(at + 1)? != 1 {
            return None;
        }
        let kind = *fields.get(at + 2)?;
        at += 4;
        match kind {
            b'u' => {
                let value = u32::from_le_bytes(fields.get(at..at + 4)?.try_into().ok()?);
                if code == 5 {
                    return Some(value);
                }
                at += 4;
            }
            b's' | b'o' => {
                let length = u32::from_le_bytes(fields.get(at..at + 4)?.try_into().ok()?);
                at = at
                    .checked_add(usize::try_from(length).ok()?)?
                    .checked_add(5)?;
            }
            b'g' => at += usize::from(*fields.get(at)?) + 2,
            _ => return None,
        }
    }
}

/// The number in a variant at the start of `body`.
fn variant(body: &[u8]) -> Option<Value> {
    match body.get(..3)? {
        [1, b'i', 0] => Some(Value::Int32(i32::from_le_bytes(
            body.get(4..8)?.try_into().ok()?,
        ))),
        [1, b'x', 0] => Some(Value::Int64(i64::from_le_bytes(
            body.get(8..16)?.try_into().ok()?,
        ))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_is_laid_out_as_the_specification_says() {
        let call = method_call(7, ["d.d", "/p", "i.i", "M", "tu"], &[1, 2, 3]);
        assert_eq!(&call[..4], [b'l', METHOD_CALL, 0, 1]);
        assert_eq!(&call[4..8], 3_u32.to_le_bytes());
        assert_eq!(&call[8..12], 7_u32.to_le_bytes());
        let fields = u32::from_le_bytes(call[12..16].try_into().unwrap()) as usize;
        assert_eq!(call.len(), (16 + fields).next_multiple_of(8) + 3);
        // Path: code, signature, length, text, zero.
        assert_eq!(&call[16..27], b"\x01\x01o\0\x02\0\0\0/p\0");
        assert_eq!(&call[32..36], b"\x02\x01s\0");
        assert!(call[16..]
            .windows(8)
            .any(|part| part == b"\x08\x01g\0\x02tu\0"));
    }

    #[test]
    fn an_answer_is_matched_with_its_call() {
        // Destination ":1.5", then the serial answered, then a signature.
        let mut fields = vec![6, 1, b's', 0];
        string(&mut fields, ":1.5");
        pad(&mut fields, 8);
        fields.extend_from_slice(&[5, 1, b'u', 0, 9, 0, 0, 0]);
        fields.extend_from_slice(&[8, 1, b'g', 0, 1, b'v', 0]);
        assert_eq!(reply_serial(&fields), Some(9));
        assert_eq!(reply_serial(&fields[..12]), None);
        assert_eq!(reply_serial(&[6, 1, b's', 0, 255, 255, 255, 255]), None);
    }

    #[test]
    fn numbers_are_read_out_of_variants() {
        assert_eq!(
            variant(&[1, b'i', 0, 0, 20, 0, 0, 0]),
            Some(Value::Int32(20))
        );
        assert_eq!(
            variant(&[1, b'x', 0, 0, 0, 0, 0, 0, 64, 13, 3, 0, 0, 0, 0, 0]),
            Some(Value::Int64(200_000))
        );
        assert_eq!(variant(&[1, b's', 0, 0]), None);
    }

    #[test]
    fn the_socket_is_found_in_an_address() {
        assert_eq!(
            socket_of("tcp:host=x;unix:path=/a/bus,guid=1").as_deref(),
            Some("/a/bus")
        );
        assert_eq!(socket_of("unix:abstract=x"), None);
    }
}
