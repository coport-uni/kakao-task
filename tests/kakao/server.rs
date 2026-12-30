//! A small HTTP server that plays Kakao on the loopback address.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::Value;

/// A request as the server received it.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub method: String,
    pub path: String,
    /// Query or form values, percent-decoding left out on purpose: the
    /// tests use values that need none.
    pub values: HashMap<String, String>,
    pub token: String,
}

/// What the server does with a request.
pub enum Reply {
    Json(u16, Value),
    /// Answers after a pause, to provoke a timeout.
    Late(Duration, Value),
    /// Closes the connection without an answer.
    Hangup,
}

pub struct FakeKakao {
    pub base_url: String,
    requests: Arc<Mutex<Vec<Request>>>,
}

impl FakeKakao {
    /// Starts the server. `respond` decides on the answer to a request.
    pub fn start(
        respond: impl Fn(&Request) -> Reply + Send + Sync + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        let respond = Arc::new(respond);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let recorded = Arc::clone(&recorded);
                let respond = Arc::clone(&respond);
                // One thread each, so a late answer blocks nobody.
                thread::spawn(move || {
                    let mut stream = stream.unwrap();
                    let request = read_request(&stream);
                    recorded.lock().unwrap().push(request.clone());
                    write_reply(&mut stream, respond(&request));
                });
            }
        });
        Self { base_url, requests }
    }

    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }

    /// The methods in order, such as `["GET", "POST", "GET"]`.
    pub fn methods(&self) -> Vec<String> {
        self.requests().into_iter().map(|r| r.method).collect()
    }
}

fn read_request(stream: &TcpStream) -> Request {
    let mut reader = BufReader::new(stream);
    let mut read_line = || {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        line.trim_end().to_owned()
    };
    let first_line = read_line();
    let mut parts = first_line.split(' ');
    let method = parts.next().unwrap().to_owned();
    let target = parts.next().unwrap().to_owned();
    let mut token = String::new();
    let mut body_length = 0;
    loop {
        let line = read_line();
        let Some((name, value)) = line.split_once(": ") else {
            break;
        };
        match name.to_lowercase().as_str() {
            "authorization" => token = value.replace("Bearer ", ""),
            "content-length" => body_length = value.parse().unwrap(),
            _ => {}
        }
    }
    let mut body = vec![0; body_length];
    reader.read_exact(&mut body).unwrap();
    let body = String::from_utf8(body).unwrap();

    let (path, query) = target.split_once('?').unwrap_or((&target, &body));
    let values = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    Request {
        method,
        path: path.to_owned(),
        values,
        token,
    }
}

fn write_reply(stream: &mut TcpStream, reply: Reply) {
    let (status, body) = match reply {
        Reply::Json(status, body) => (status, body.to_string()),
        Reply::Late(pause, body) => {
            thread::sleep(pause);
            (200, body.to_string())
        }
        Reply::Hangup => return,
    };
    // The client may be gone after a timeout, so the result is ignored.
    let _ = write!(
        stream,
        "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
}
