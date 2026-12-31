//! Receives the browser's return from the Kakao login page.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, TcpListener, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use percent_encoding::percent_decode_str;

use crate::login::LoginError;

pub(crate) const CALLBACK_PATH: &str = "/oauth";

const POLL_PAUSE: Duration = Duration::from_millis(50);
/// Browsers open spare connections and send nothing on them. They must
/// not hold up the real one for long.
const READ_LIMIT: Duration = Duration::from_secs(1);
/// Generous, because a browser sends every cookie kept for `localhost`.
const MAX_HEAD_BYTES: usize = 64 * 1024;
const HEAD_END: &[u8] = b"\r\n\r\n";

/// Listens on both addresses `localhost` can stand for.
pub(crate) struct CallbackListener {
    listeners: Vec<TcpListener>,
    port: u16,
}

impl CallbackListener {
    /// Takes the port on both addresses. If another program holds one of
    /// them, the browser could hand the code to that program.
    pub(crate) fn bind(port: u16) -> Result<Self, LoginError> {
        let bind_first = || -> io::Result<(TcpListener, u16)> {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
            let port = listener.local_addr()?.port();
            Ok((listener, port))
        };
        let (listener, port) =
            bind_first().map_err(|_| LoginError::PortInUse)?;
        let mut listeners = vec![listener];
        match TcpListener::bind((Ipv6Addr::LOCALHOST, port)) {
            Ok(listener) => listeners.push(listener),
            Err(error) if is_taken(&error) => {
                return Err(LoginError::PortInUse);
            }
            // A PC without IPv6 does not need the second address.
            Err(_) => {}
        }
        for listener in &listeners {
            listener
                .set_nonblocking(true)
                .map_err(|_| LoginError::PortInUse)?;
        }
        Ok(Self { listeners, port })
    }

    pub(crate) fn port(&self) -> u16 {
        self.port
    }

    /// Waits for the code that belongs to `state`.
    ///
    /// Any other request is turned away without ending the wait, so that
    /// another web page cannot slip in its code or stop the login.
    pub(crate) fn wait_for_code(
        &self,
        state: &str,
        time_limit: Duration,
    ) -> Result<String, LoginError> {
        let deadline = Instant::now() + time_limit;
        while Instant::now() < deadline {
            for listener in &self.listeners {
                let Ok((stream, _)) = listener.accept() else {
                    continue;
                };
                if let Some(result) = answer(stream, state) {
                    return result;
                }
            }
            thread::sleep(POLL_PAUSE);
        }
        Err(LoginError::TimedOut)
    }
}

fn is_taken(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied
    )
}

/// Answers one request. Returns `None` when it is not the awaited one.
fn answer(
    mut stream: TcpStream,
    state: &str,
) -> Option<Result<String, LoginError>> {
    let head = read_head(&mut stream).ok()?;
    let result = parse_callback(&head, state);
    let (status, text) = match &result {
        Some(Ok(_)) => ("200 OK", "Done. Go back to the terminal."),
        Some(Err(_)) => ("200 OK", "The login was cancelled."),
        None => ("400 Bad Request", "This is not the awaited login."),
    };
    // Whether the browser shows the page has no effect on the login.
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\n\
         Content-Length: {}\r\nCache-Control: no-store\r\n\
         Referrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
    result
}

/// Reads up to the end of the headers.
fn read_head(stream: &mut TcpStream) -> io::Result<String> {
    // On Windows the stream inherits this from its listener.
    stream.set_nonblocking(false)?;
    stream.set_write_timeout(Some(READ_LIMIT))?;
    let deadline = Instant::now() + READ_LIMIT;
    let mut head = Vec::new();
    let mut chunk = [0; 4096];
    while !head.windows(HEAD_END.len()).any(|part| part == HEAD_END) {
        let time_left = deadline.saturating_duration_since(Instant::now());
        if time_left.is_zero() || head.len() > MAX_HEAD_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        stream.set_read_timeout(Some(time_left))?;
        let length = stream.read(&mut chunk)?;
        if length == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        head.extend_from_slice(&chunk[..length]);
    }
    String::from_utf8(head).map_err(|_| io::ErrorKind::InvalidData.into())
}

fn parse_callback(
    head: &str,
    state: &str,
) -> Option<Result<String, LoginError>> {
    let target = head.strip_prefix("GET ")?.split(' ').next()?;
    let (path, query) = target.split_once('?')?;
    let values: HashMap<&str, String> = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .filter_map(|(name, value)| {
            let value = percent_decode_str(value).decode_utf8().ok()?;
            Some((name, value.into_owned()))
        })
        .collect();
    if path != CALLBACK_PATH || values.get("state")? != state {
        return None;
    }
    match values.get("code") {
        Some(code) if !code.is_empty() => Some(Ok(code.clone())),
        _ if values.contains_key("error") => Some(Err(LoginError::Denied)),
        _ => None,
    }
}
