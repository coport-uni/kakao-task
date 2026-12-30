//! Checks A10 to A13: storage and renewal of the login.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kakao_task::api::TokenSource;
use kakao_task::credentials::{
    Cipher, CipherError, CredentialStore, Credentials, StoreError,
};
use kakao_task::error::ApiError;
use kakao_task::tokens::StoredTokens;
use serde_json::{json, Value};

use crate::server::{FakeKakao, Reply};
use crate::support::PATIENT;

const OLD_ACCESS: &str = "invented-access-1";
const NEW_ACCESS: &str = "invented-access-2";
const OLD_REFRESH: &str = "invented-refresh-1";
const NEW_REFRESH: &str = "invented-refresh-2";
const HOUR_SECS: u64 = 60 * 60;
const MONTH_SECS: u64 = 30 * 24 * HOUR_SECS;
const HELPER_DIRECTORY: &str = "KAKAO_TASK_TEST_DIRECTORY";
const HELPER_URL: &str = "KAKAO_TASK_TEST_URL";

/// Stands in for DPAPI: scrambles the bytes.
struct FakeCipher;

const SCRAMBLE: u8 = 0x5a;

impl Cipher for FakeCipher {
    fn encrypt(&self, plain: &[u8]) -> Result<Vec<u8>, CipherError> {
        Ok(plain.iter().map(|byte| byte ^ SCRAMBLE).collect())
    }

    fn decrypt(&self, secret: &[u8]) -> Result<Vec<u8>, CipherError> {
        self.encrypt(secret)
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// A new folder below `target/`. It is left there, `cargo clean` is the
/// way to remove it.
fn new_directory() -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let number = COUNTER.fetch_add(1, Ordering::Relaxed);
    Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("{}-{nanos}-{number}", std::process::id()))
}

fn store(directory: &Path) -> CredentialStore {
    CredentialStore::new(directory.to_owned(), Box::new(FakeCipher))
}

fn credentials(access_lifetime: u64) -> Credentials {
    Credentials {
        client_id: "invented-key".to_owned(),
        client_secret: "invented-secret".to_owned(),
        access_token: OLD_ACCESS.to_owned(),
        access_expires_at: now_secs() + access_lifetime,
        refresh_token: OLD_REFRESH.to_owned(),
        refresh_expires_at: now_secs() + MONTH_SECS,
        scopes: vec!["talk_calendar_task".to_owned()],
    }
}

/// Makes a folder that holds `credentials`.
fn save_new(credentials: &Credentials) -> PathBuf {
    let directory = new_directory();
    let store = store(&directory);
    store.lock().unwrap().save(credentials).unwrap();
    directory
}

fn tokens(server: &FakeKakao, directory: &Path) -> StoredTokens {
    StoredTokens::with_base_url(&server.base_url, PATIENT, store(directory))
}

fn short_reply() -> Value {
    json!({
        "token_type": "bearer",
        "access_token": NEW_ACCESS,
        "expires_in": 6 * HOUR_SECS,
    })
}

fn full_reply() -> Value {
    let mut reply = short_reply();
    reply["refresh_token"] = json!(NEW_REFRESH);
    reply["refresh_token_expires_in"] = json!(2 * MONTH_SECS);
    reply
}

#[test]
fn a10_renewal_keeps_or_replaces_the_refresh_token() {
    let old_expiry = credentials(0).refresh_expires_at;
    let cases = [
        (short_reply(), OLD_REFRESH, old_expiry),
        (full_reply(), NEW_REFRESH, now_secs() + 2 * MONTH_SECS),
    ];
    for (reply, refresh_token, refresh_expiry) in cases {
        let server = FakeKakao::start(move |_| Reply::Json(200, reply.clone()));
        let directory = save_new(&credentials(HOUR_SECS));
        let token = tokens(&server, &directory).refresh(OLD_ACCESS);
        assert_eq!(token.as_deref(), Ok(NEW_ACCESS));

        let sent = &server.requests()[0];
        assert_eq!(sent.path, "/oauth/token");
        assert_eq!(sent.values["grant_type"], "refresh_token");
        assert_eq!(sent.values["client_id"], "invented-key");
        assert_eq!(sent.values["client_secret"], "invented-secret");
        assert_eq!(sent.values["refresh_token"], OLD_REFRESH);

        let saved = store(&directory).load().ok().unwrap();
        assert_eq!(saved.access_token, NEW_ACCESS);
        assert!(saved.access_expires_at >= now_secs() + 5 * HOUR_SECS);
        assert_eq!(saved.refresh_token, refresh_token);
        assert!(saved.refresh_expires_at.abs_diff(refresh_expiry) < 60);
        assert_eq!(saved.scopes, ["talk_calendar_task"]);
    }
}

#[test]
fn a10_token_is_renewed_five_minutes_before_expiry() {
    let cases = [(4 * 60, NEW_ACCESS, 1), (6 * 60, OLD_ACCESS, 0)];
    for (lifetime, expected, request_count) in cases {
        let server = FakeKakao::start(|_| Reply::Json(200, short_reply()));
        let directory = save_new(&credentials(lifetime));
        let token = tokens(&server, &directory).access_token();
        assert_eq!(token.as_deref(), Ok(expected));
        assert_eq!(server.requests().len(), request_count);
    }
}

#[test]
fn a10_failed_renewal_keeps_the_login() {
    let failure =
        |error: &str, code: &str| json!({ "error": error, "error_code": code });
    let expired = failure("invalid_grant", "KOE322");
    let wrong_key = failure("invalid_client", "KOE010");
    let too_many = failure("invalid_request", "KOE237");
    let cases = [
        (400, expired, ApiError::LoginRequired),
        (401, wrong_key, ApiError::LoginRequired),
        (400, too_many, ApiError::QuotaExceeded),
        (500, json!({}), ApiError::UnexpectedStatus { status: 500 }),
        (200, json!({}), ApiError::InvalidResponse),
    ];
    for (status, reply, expected) in cases {
        let server =
            FakeKakao::start(move |_| Reply::Json(status, reply.clone()));
        let before = credentials(HOUR_SECS);
        let directory = save_new(&before);
        let result = tokens(&server, &directory).refresh(OLD_ACCESS);
        assert_eq!(result, Err(expected));
        assert_eq!(server.requests().len(), 1);
        assert!(store(&directory).load().ok().unwrap() == before);
    }
}

#[test]
fn a10_missing_login_asks_for_one() {
    let server = FakeKakao::start(|_| Reply::Json(200, short_reply()));
    let tokens = tokens(&server, &new_directory());
    assert_eq!(tokens.access_token(), Err(ApiError::LoginRequired));
    assert_eq!(tokens.refresh(OLD_ACCESS), Err(ApiError::LoginRequired));
    assert!(server.requests().is_empty());
}

/// Runs as a process of its own for the check below. In a normal test
/// run the variables are missing and there is nothing to do.
#[test]
fn a11_helper_process() {
    let (Ok(directory), Ok(base_url)) =
        (env::var(HELPER_DIRECTORY), env::var(HELPER_URL))
    else {
        return;
    };
    let store = store(Path::new(&directory));
    let tokens = StoredTokens::with_base_url(&base_url, PATIENT, store);
    assert_eq!(tokens.refresh(OLD_ACCESS).as_deref(), Ok(NEW_ACCESS));
}

#[test]
fn a11_two_processes_renew_once() {
    // The pause makes sure that both processes want the token at once.
    let pause = Duration::from_millis(700);
    let server = FakeKakao::start(move |_| Reply::Late(pause, full_reply()));
    let directory = save_new(&credentials(HOUR_SECS));
    let spawn = || {
        Command::new(env::current_exe().unwrap())
            .args(["--exact", "tokens::a11_helper_process"])
            .env(HELPER_DIRECTORY, &directory)
            .env(HELPER_URL, &server.base_url)
            .spawn()
            .unwrap()
    };
    for mut process in [spawn(), spawn()] {
        assert!(process.wait().unwrap().success());
    }
    assert_eq!(server.requests().len(), 1);
    let saved = store(&directory).load().ok().unwrap();
    assert_eq!(saved.refresh_token, NEW_REFRESH);
}

#[test]
fn a12_unfinished_write_leaves_the_old_login() {
    let before = credentials(HOUR_SECS);
    let mut after = before.clone();
    after.access_token = NEW_ACCESS.to_owned();
    let directory = save_new(&before);
    let store = store(&directory);

    // What a crash between writing and swapping leaves behind.
    let temporary = directory.join("credentials.tmp");
    fs::write(&temporary, "half a fi").unwrap();
    assert!(store.load().ok().unwrap() == before);
    store.lock().unwrap().save(&after).unwrap();
    assert!(store.load().ok().unwrap() == after);

    // A folder in its place makes writing the temporary file fail. The
    // finished file must not have been touched by then.
    fs::create_dir(&temporary).unwrap();
    let result = store.lock().unwrap().save(&before);
    assert_eq!(result, Err(StoreError::Unavailable));
    assert!(store.load().ok().unwrap() == after);
}

#[cfg(windows)]
#[test]
fn a13_windows_encrypts_and_notices_a_change() {
    use kakao_task::dpapi::DpapiCipher;

    let directory = new_directory();
    let store = CredentialStore::new(directory.clone(), Box::new(DpapiCipher));
    let saved = credentials(HOUR_SECS);
    store.lock().unwrap().save(&saved).unwrap();
    assert!(store.load().ok().unwrap() == saved);

    let path = directory.join("credentials.bin");
    let secret = fs::read(&path).unwrap();
    let visible = String::from_utf8_lossy(&secret);
    assert!(!visible.contains("invented"));
    assert!(!visible.contains("access_token"));

    for position in [0, secret.len() / 2, secret.len() - 1] {
        let mut changed = secret.clone();
        changed[position] ^= 1;
        fs::write(&path, changed).unwrap();
        assert_eq!(store.load().err(), Some(StoreError::Damaged));
    }
}
