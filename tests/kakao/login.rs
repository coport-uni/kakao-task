//! Check A9: only the browser's own return completes a login.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use kakao_task::credentials::Credentials;
use kakao_task::error::ApiError;
use kakao_task::login::{AppKey, LoginError, LoginFlow};
use serde_json::{json, Value};

use crate::server::{FakeKakao, Reply};
use crate::support::PATIENT;

const CODE: &str = "invented-code";
const FREE_PORT: u16 = 0;

/// What the stand-in browser knows from the login address.
#[derive(Clone)]
pub struct LoginPage {
    address: String,
    values: HashMap<String, String>,
    port: u16,
}

impl LoginPage {
    pub fn new(address: &str) -> Self {
        let (_, query) = address.split_once('?').unwrap();
        let values: HashMap<_, _> = query
            .split('&')
            .map(|pair| pair.split_once('=').unwrap())
            .map(|(name, value)| (name.to_owned(), decode(value)))
            .collect();
        let port = values["redirect_uri"]
            .strip_prefix("http://localhost:")
            .and_then(|rest| rest.strip_suffix("/oauth"))
            .unwrap()
            .parse()
            .unwrap();
        Self {
            address: address.to_owned(),
            values,
            port,
        }
    }

    pub fn state(&self) -> &str {
        &self.values["state"]
    }

    /// Requests `target` and returns the HTTP status.
    pub fn visit(&self, target: &str) -> String {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
        send(stream.unwrap(), "GET", target)
    }
}

fn decode(text: &str) -> String {
    percent_encoding::percent_decode_str(text)
        .decode_utf8()
        .unwrap()
        .into_owned()
}

fn send(mut stream: TcpStream, method: &str, target: &str) -> String {
    write!(
        stream,
        "{method} {target} HTTP/1.1\r\nHost: localhost\r\n\r\n"
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer.split(' ').nth(1).unwrap().to_owned()
}

fn key() -> AppKey {
    AppKey {
        client_id: "invented-key".to_owned(),
        client_secret: "invented-secret".to_owned(),
    }
}

fn token_reply() -> Value {
    json!({
        "token_type": "bearer",
        "access_token": "invented-access",
        "expires_in": 21600,
        "refresh_token": "invented-refresh",
        "refresh_token_expires_in": 5184000,
        "scope": "profile_nickname talk_calendar_task",
    })
}

fn serve_tokens() -> FakeKakao {
    FakeKakao::start(|_| Reply::Json(200, token_reply()))
}

/// Logs in with `browse` as the browser. Returns the login's result and
/// what the browser returned.
fn log_in<T: Send + 'static>(
    server: &FakeKakao,
    time_limit: Duration,
    browse: impl FnOnce(LoginPage) -> T + Send + 'static,
) -> (Result<Credentials, LoginError>, T) {
    let (sender, receiver) = mpsc::channel();
    let flow = LoginFlow::with_base_url(
        &server.base_url,
        PATIENT,
        FREE_PORT,
        time_limit,
    );
    let result = flow.run(&key(), |address| {
        let page = LoginPage::new(address);
        thread::spawn(move || sender.send(browse(page)));
        true
    });
    (result, receiver.recv_timeout(PATIENT).unwrap())
}

fn error(result: Result<Credentials, LoginError>) -> LoginError {
    result.err().unwrap()
}

#[test]
fn a9_login_exchanges_the_code() {
    let server = serve_tokens();
    let (result, page) = log_in(&server, PATIENT, |page| {
        let state = page.state();
        let status = page.visit(&format!("/oauth?code={CODE}&state={state}"));
        assert_eq!(status, "200");
        page
    });
    let start = format!("{}/oauth/authorize?", server.base_url);
    assert!(page.address.starts_with(&start));
    assert_eq!(page.values["response_type"], "code");
    assert_eq!(page.values["client_id"], "invented-key");
    assert_eq!(page.values["scope"], "talk_calendar_task");
    assert!(!page.address.contains("invented-secret"));

    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    let sent = &requests[0];
    assert_eq!((&*sent.method, &*sent.path), ("POST", "/oauth/token"));
    assert_eq!(sent.values["grant_type"], "authorization_code");
    assert_eq!(sent.values["client_id"], "invented-key");
    assert_eq!(sent.values["client_secret"], "invented-secret");
    assert_eq!(sent.values["code"], CODE);
    let redirect_uri = decode(&sent.values["redirect_uri"]);
    assert_eq!(redirect_uri, page.values["redirect_uri"]);

    let credentials = result.ok().unwrap();
    assert_eq!(credentials.client_id, "invented-key");
    assert_eq!(credentials.client_secret, "invented-secret");
    assert_eq!(credentials.access_token, "invented-access");
    assert_eq!(credentials.refresh_token, "invented-refresh");
    let lifetime =
        credentials.refresh_expires_at - credentials.access_expires_at;
    assert_eq!(lifetime, 5184000 - 21600);
    assert_eq!(credentials.scopes.len(), 2);
}

#[test]
fn a9_foreign_requests_are_turned_away() {
    let server = serve_tokens();
    let (result, statuses) = log_in(&server, PATIENT, |page| {
        let state = page.state();
        let right = format!("/oauth?code={CODE}&state={state}");
        let post = || {
            let address = (Ipv4Addr::LOCALHOST, page.port);
            send(TcpStream::connect(address).unwrap(), "POST", &right)
        };
        let statuses = [
            page.visit(&format!("/oauth?code={CODE}&state=wrong")),
            page.visit(&format!("/oauth?code={CODE}&state={state}0")),
            page.visit(&format!("/oauth?code={CODE}&state=")),
            page.visit(&format!("/oauth?code={CODE}")),
            page.visit(&format!("/other?code={CODE}&state={state}")),
            page.visit(&format!("/oauth?state={state}")),
            page.visit("/oauth?error=access_denied"),
            page.visit("/favicon.ico"),
            post(),
        ];
        // Ends the wait. It would be too late if one had been accepted.
        page.visit(&format!("/oauth?error=access_denied&state={state}"));
        statuses
    });
    assert_eq!(statuses, ["400"; 9]);
    assert_eq!(error(result), LoginError::Denied);
    assert!(server.requests().is_empty());
}

#[test]
fn a9_foreign_request_does_not_stop_the_login() {
    let server = serve_tokens();
    let (result, _) = log_in(&server, PATIENT, |page| {
        page.visit("/oauth?code=foreign&state=wrong");
        // A spare connection without a request, as browsers open them.
        let silent = TcpStream::connect((Ipv4Addr::LOCALHOST, page.port));
        let state = page.state();
        page.visit(&format!("/oauth?code={CODE}&state={state}"));
        drop(silent);
    });
    assert!(result.is_ok());
    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].values["code"], CODE);
}

#[test]
fn a9_localhost_may_mean_ipv6() {
    let server = serve_tokens();
    let (result, _) = log_in(&server, PATIENT, |page| {
        let stream = TcpStream::connect((Ipv6Addr::LOCALHOST, page.port));
        let state = page.state();
        let target = format!("/oauth?code={CODE}&state={state}");
        send(stream.unwrap(), "GET", &target)
    });
    assert!(result.is_ok());
}

#[test]
fn a9_cancelled_login_requests_no_token() {
    let server = serve_tokens();
    let (result, _) = log_in(&server, PATIENT, |page| {
        let state = page.state();
        page.visit(&format!("/oauth?error=access_denied&state={state}"))
    });
    assert_eq!(error(result), LoginError::Denied);
    assert!(server.requests().is_empty());
}

#[test]
fn a9_every_login_has_a_new_state() {
    let server = serve_tokens();
    let states: Vec<String> = (0..2)
        .map(|_| {
            let (result, state) =
                log_in(&server, Duration::ZERO, |page| page.state().to_owned());
            assert_eq!(error(result), LoginError::TimedOut);
            state
        })
        .collect();
    assert_ne!(states[0], states[1]);
    assert!(states.iter().all(|state| state.len() == 64));
}

#[test]
fn a9_unusable_token_replies_are_errors() {
    let mut other_scope = token_reply();
    other_scope["scope"] = json!("profile_nickname");
    let mut no_refresh = token_reply();
    no_refresh.as_object_mut().unwrap().remove("refresh_token");
    let refused = json!({ "error": "invalid_client" });
    let invalid = LoginError::Api(ApiError::InvalidResponse);
    let cases = [
        (200, other_scope, LoginError::ScopeMissing),
        (200, no_refresh, invalid),
        (401, refused, LoginError::KeyRefused),
    ];
    for (status, reply, expected) in cases {
        let server =
            FakeKakao::start(move |_| Reply::Json(status, reply.clone()));
        let (result, _) = log_in(&server, PATIENT, |page| {
            let state = page.state();
            page.visit(&format!("/oauth?code={CODE}&state={state}"))
        });
        assert_eq!(error(result), expected);
    }
}

#[test]
fn a9_taken_port_or_missing_browser_ends_the_login() {
    let server = serve_tokens();
    let run = |port| {
        LoginFlow::with_base_url(&server.base_url, PATIENT, port, PATIENT)
            .run(&key(), |_| false)
    };
    let on_ipv4 = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let on_ipv6 = TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).unwrap();
    for listener in [on_ipv4, on_ipv6] {
        let port = listener.local_addr().unwrap().port();
        assert_eq!(error(run(port)), LoginError::PortInUse);
    }
    assert_eq!(error(run(FREE_PORT)), LoginError::BrowserFailed);
}
