//! Source RCON remote console (vanilla Java / PocketMine
//! wire protocol), off by default.
//!
//! Security posture (the reason this is not a plain TCP
//! console): the listener only starts when the operator
//! sets `enable-rcon=true` AND a password of at least
//! [`MIN_PASSWORD_LEN`] chars in server.properties; the
//! default bind is loopback only (`rcon.bind-address`),
//! so enabling it never exposes it to the network by
//! accident. Auth is one attempt per connection,
//! constant-time compared, with a per-IP failure cooldown
//! and a pre-auth timeout; unauthenticated connections
//! can run nothing. Commands dispatch on the tick thread
//! through server.rs (`server.remote_command` plugin
//! event, cancellable/mutable) exactly like the trusted
//! local console -- RCON is plaintext on the wire (the
//! vanilla protocol has no TLS), so a non-loopback bind
//! should sit behind a VPN/firewall, which the startup
//! log says out loud when the bind is not loopback.
//!
//! Wire format (Source RCON): little-endian i32 size
//! (bytes after this field), i32 id, i32 type, payload
//! bytes, 0x00, 0x00. Types: 3 = login (payload =
//! password), 2 = command (client->server) and auth
//! response (server->client, id -1 = failed), 0 =
//! response value. Long responses are split into
//! <= 4096-byte payload packets with the same id, like
//! vanilla.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const MIN_PASSWORD_LEN: usize = 8;
const MAX_PACKET: usize = 8192;
const MAX_RESPONSE_CHUNK: usize = 4000;
const MAX_CONNECTIONS: usize = 8;
const AUTH_TIMEOUT: Duration = Duration::from_secs(10);
const IDLE_TIMEOUT: Duration = Duration::from_secs(600);
const FAIL_LIMIT: u32 = 5;
const FAIL_COOLDOWN: Duration = Duration::from_secs(60);

const TYPE_RESPONSE: i32 = 0;
const TYPE_COMMAND: i32 = 2;
const TYPE_LOGIN: i32 = 3;

/// Why an enabled RCON config must not start, if it must
/// not. `None` = safe to bind. Checked before any socket
/// opens, so a weak/empty password can never briefly
/// expose an unauthenticated console.
pub fn refusal(password: &str) -> Option<String> {
    if password.chars().count() < MIN_PASSWORD_LEN {
        return Some(format!(
            "enable-rcon=true but rcon.password is empty or \
             shorter than {MIN_PASSWORD_LEN} characters; \
             RCON not started (set a strong rcon.password \
             in server.properties and restart)"));
    }
    None
}

/// Constant-time equality: the compare does not exit on
/// the first differing byte, and length difference is
/// folded in instead of returned early.
fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = (a.len() ^ b.len()) as u32;
    let n = a.len().max(b.len());
    for i in 0..n {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        diff |= (x ^ y) as u32;
    }
    diff == 0
}

#[derive(Debug, PartialEq, Eq)]
struct Packet {
    id: i32,
    kind: i32,
    payload: String,
}

fn encode(id: i32, kind: i32, payload: &str) -> Vec<u8> {
    let size = 4 + 4 + payload.len() + 2;
    let mut out = Vec::with_capacity(4 + size);
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(payload.as_bytes());
    out.push(0);
    out.push(0);
    out
}

/// Read one packet. `Ok(None)` = clean EOF before a new
/// packet. Oversized/truncated/malformed packets are
/// errors and the caller drops the connection: a remote
/// console never tries to resync on garbage.
fn read_packet(stream: &mut TcpStream) -> std::io::Result<Option<Packet>> {
    let mut head = [0u8; 4];
    match stream.read_exact(&mut head) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
            return Ok(None);
        }
        Err(e) => return Err(e),
    }
    let size = i32::from_le_bytes(head);
    if size < 10 || size as usize > MAX_PACKET {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("rcon packet size {size} out of range")));
    }
    let mut body = vec![0u8; size as usize];
    stream.read_exact(&mut body)?;
    let id = i32::from_le_bytes(body[0..4].try_into().unwrap());
    let kind = i32::from_le_bytes(body[4..8].try_into().unwrap());
    let payload_bytes = &body[8..];
    // Payload is NUL-terminated, then an empty string's
    // NUL. Anything after the first NUL must be that one
    // terminator only.
    let end = payload_bytes.iter().position(|b| *b == 0)
        .ok_or_else(|| std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "rcon payload not NUL-terminated"))?;
    if payload_bytes[end..].iter().any(|b| *b != 0)
        || payload_bytes.len() - end != 2
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "rcon payload has trailing bytes"));
    }
    let payload = String::from_utf8_lossy(&payload_bytes[..end])
        .into_owned();
    Ok(Some(Packet { id, kind, payload }))
}

fn write_response(
    stream: &mut TcpStream, id: i32, text: &str,
) -> std::io::Result<()> {
    if text.is_empty() {
        return stream.write_all(&encode(id, TYPE_RESPONSE, ""));
    }
    let mut rest = text;
    while !rest.is_empty() {
        let mut cut = rest.len().min(MAX_RESPONSE_CHUNK);
        while cut > 0 && !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        let (chunk, tail) = rest.split_at(cut);
        stream.write_all(&encode(id, TYPE_RESPONSE, chunk))?;
        rest = tail;
    }
    Ok(())
}

type Dispatch = Arc<dyn Fn(&str, SocketAddr) -> String + Send + Sync>;
type Log = Arc<dyn Fn(String) + Send + Sync>;

struct Shared {
    password: String,
    dispatch: Dispatch,
    log: Log,
    active: AtomicUsize,
    /// ip -> (consecutive failures, blocked-until)
    failures: Mutex<HashMap<IpAddr, (u32, Option<Instant>)>>,
}

impl Shared {
    fn blocked(&self, ip: IpAddr) -> bool {
        let map = self.failures.lock().unwrap();
        matches!(map.get(&ip), Some((_, Some(until)))
            if *until > Instant::now())
    }
    fn record_failure(&self, ip: IpAddr) {
        let mut map = self.failures.lock().unwrap();
        let entry = map.entry(ip).or_insert((0, None));
        entry.0 += 1;
        if entry.0 >= FAIL_LIMIT {
            entry.1 = Some(Instant::now() + FAIL_COOLDOWN);
            entry.0 = 0;
        }
    }
    fn record_success(&self, ip: IpAddr) {
        self.failures.lock().unwrap().remove(&ip);
    }
}

fn handle_connection(mut stream: TcpStream, shared: Arc<Shared>) {
    let peer = match stream.peer_addr() {
        Ok(p) => p,
        Err(_) => return,
    };
    if shared.blocked(peer.ip()) {
        (shared.log)(format!(
            "[rcon] refused {peer}: too many failed logins, \
             cooling down"));
        return;
    }
    let _ = stream.set_read_timeout(Some(AUTH_TIMEOUT));
    let _ = stream.set_nodelay(true);
    // Exactly one login attempt, first packet, type 3.
    let login = match read_packet(&mut stream) {
        Ok(Some(p)) => p,
        _ => return,
    };
    if login.kind != TYPE_LOGIN
        || !ct_eq(login.payload.as_bytes(),
                  shared.password.as_bytes())
    {
        shared.record_failure(peer.ip());
        (shared.log)(format!("[rcon] failed login from {peer}"));
        // Vanilla auth-failure shape: type 2, id -1. A
        // short delay slows online guessing further.
        let _ = stream.write_all(&encode(-1, TYPE_COMMAND, ""));
        std::thread::sleep(Duration::from_millis(500));
        return;
    }
    shared.record_success(peer.ip());
    if stream.write_all(&encode(login.id, TYPE_COMMAND, ""))
        .is_err()
    {
        return;
    }
    (shared.log)(format!("[rcon] {peer} authenticated"));
    let _ = stream.set_read_timeout(Some(IDLE_TIMEOUT));
    loop {
        let packet = match read_packet(&mut stream) {
            Ok(Some(p)) => p,
            _ => break,
        };
        match packet.kind {
            TYPE_COMMAND => {
                let command = packet.payload.trim();
                if command.is_empty() {
                    if write_response(&mut stream, packet.id, "")
                        .is_err()
                    {
                        break;
                    }
                    continue;
                }
                // Audit head only: full command lines can
                // carry secrets (e.g. a plugin command
                // argument), the head cannot.
                let head = command.trim_start_matches('/')
                    .split_whitespace().next().unwrap_or("");
                (shared.log)(format!(
                    "[rcon] {peer} ran /{head}"));
                let out = (shared.dispatch)(command, peer);
                if write_response(&mut stream, packet.id, &out)
                    .is_err()
                {
                    break;
                }
            }
            // Some clients send an empty type-0 packet to
            // detect multi-packet response ends; echo it.
            TYPE_RESPONSE => {
                if stream.write_all(&encode(
                    packet.id, TYPE_RESPONSE, "")).is_err()
                {
                    break;
                }
            }
            _ => break,
        }
    }
    (shared.log)(format!("[rcon] {peer} disconnected"));
}

/// Bind and serve on a background thread until `stopping`
/// reports true. Returns the bound address. The caller
/// owns config validation ([`refusal`]) and logging of
/// the bind; a bind error is returned, never swallowed.
pub fn spawn(
    bind: SocketAddr,
    password: String,
    dispatch: Dispatch,
    log: Log,
    stopping: Arc<dyn Fn() -> bool + Send + Sync>,
) -> std::io::Result<SocketAddr> {
    let listener = TcpListener::bind(bind)?;
    let addr = listener.local_addr()?;
    listener.set_nonblocking(true)?;
    let shared = Arc::new(Shared {
        password,
        dispatch,
        log,
        active: AtomicUsize::new(0),
        failures: Mutex::new(HashMap::new()),
    });
    std::thread::Builder::new()
        .name("velors-rcon".into())
        .spawn(move || {
            while !stopping() {
                match listener.accept() {
                    Ok((stream, _)) => {
                        if shared.active.load(Ordering::SeqCst)
                            >= MAX_CONNECTIONS
                        {
                            drop(stream);
                            continue;
                        }
                        shared.active.fetch_add(1, Ordering::SeqCst);
                        let conn_shared = shared.clone();
                        let spawned = std::thread::Builder::new()
                            .name("velors-rcon-conn".into())
                            .spawn(move || {
                                handle_connection(
                                    stream, conn_shared.clone());
                                conn_shared.active.fetch_sub(
                                    1, Ordering::SeqCst);
                            });
                        if spawned.is_err() {
                            shared.active.fetch_sub(1, Ordering::SeqCst);
                        }
                    }
                    Err(e) if e.kind()
                        == std::io::ErrorKind::WouldBlock =>
                    {
                        std::thread::sleep(
                            Duration::from_millis(100));
                    }
                    Err(_) => {
                        std::thread::sleep(
                            Duration::from_millis(100));
                    }
                }
            }
        })?;
    Ok(addr)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_server() -> SocketAddr {
        spawn(
            "127.0.0.1:0".parse().unwrap(),
            "correct horse".into(),
            Arc::new(|cmd: &str, _| format!("ran:{cmd}")),
            Arc::new(|_| {}),
            Arc::new(|| false),
        ).unwrap()
    }

    fn client(addr: SocketAddr) -> TcpStream {
        let s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s
    }

    #[test]
    fn refusal_requires_strong_password() {
        assert!(refusal("").is_some());
        assert!(refusal("short").is_some());
        assert!(refusal("long-enough").is_none());
    }

    #[test]
    fn ct_eq_matches_only_equal() {
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd"));
        assert!(!ct_eq(b"abc", b"abcd"));
        assert!(!ct_eq(b"", b"x"));
    }

    #[test]
    fn login_then_command_round_trip() {
        let addr = test_server();
        let mut s = client(addr);
        s.write_all(&encode(7, TYPE_LOGIN, "correct horse"))
            .unwrap();
        let auth = read_packet(&mut s).unwrap().unwrap();
        assert_eq!((auth.id, auth.kind), (7, TYPE_COMMAND));
        s.write_all(&encode(8, TYPE_COMMAND, "say hi")).unwrap();
        let out = read_packet(&mut s).unwrap().unwrap();
        assert_eq!((out.id, out.kind), (8, TYPE_RESPONSE));
        assert_eq!(out.payload, "ran:say hi");
    }

    #[test]
    fn wrong_password_and_command_before_login_refused() {
        let addr = test_server();
        let mut s = client(addr);
        s.write_all(&encode(1, TYPE_LOGIN, "wrong password"))
            .unwrap();
        let auth = read_packet(&mut s).unwrap().unwrap();
        assert_eq!(auth.id, -1);
        // Command as first packet: never dispatched.
        let mut s2 = client(addr);
        s2.write_all(&encode(2, TYPE_COMMAND, "stop")).unwrap();
        let auth2 = read_packet(&mut s2).unwrap().unwrap();
        assert_eq!(auth2.id, -1);
    }

    #[test]
    fn oversized_packet_rejected() {
        let addr = test_server();
        let mut s = client(addr);
        s.write_all(&((MAX_PACKET as i32 + 1).to_le_bytes()))
            .unwrap();
        // Server drops the connection without a reply.
        let mut buf = [0u8; 1];
        assert!(matches!(s.read(&mut buf), Ok(0) | Err(_)));
    }
}
