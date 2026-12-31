//! Invented tasks and in-memory stand-ins shared by the checks.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kakao_task::api::{KakaoClient, TokenSource};
use kakao_task::credentials::{Cipher, CipherError};
use kakao_task::error::ApiError;
use kakao_task::service::{ChangeLog, LogEntry, LogError, WriteStage};
use serde_json::{json, Value};

use crate::server::FakeKakao;

pub const FIRST_TOKEN: &str = "invented-token-1";
pub const SECOND_TOKEN: &str = "invented-token-2";
pub const PATIENT: Duration = Duration::from_secs(10);

pub fn task(id: &str, content: &str, status: &str) -> Value {
    json!({
        "task_id": id,
        "content": content,
        "status": status,
        "bookmark": false,
        "authorized": true,
    })
}

pub fn page(tasks: &[Value], has_next: bool) -> Value {
    json!({ "tasks": tasks, "count": tasks.len(), "has_next": has_next })
}

/// Hands out the first token until it is refreshed.
#[derive(Default)]
pub struct FakeTokens {
    pub refused: Mutex<Vec<String>>,
}

impl TokenSource for FakeTokens {
    fn access_token(&self) -> Result<String, ApiError> {
        Ok(FIRST_TOKEN.to_owned())
    }

    fn refresh(&self, rejected: &str) -> Result<String, ApiError> {
        self.refused.lock().unwrap().push(rejected.to_owned());
        Ok(SECOND_TOKEN.to_owned())
    }
}

pub fn client(server: &FakeKakao, timeout: Duration) -> KakaoClient {
    let tokens = Arc::new(FakeTokens::default());
    KakaoClient::with_base_url(&server.base_url, timeout, tokens)
}

/// A change log in memory that can be told to fail.
#[derive(Default)]
pub struct FakeLog {
    pub entries: Mutex<Vec<LogEntry>>,
    pub fails_to_count: bool,
    pub fails_to_append: bool,
}

impl FakeLog {
    pub fn stages(&self) -> Vec<WriteStage> {
        let entries = self.entries.lock().unwrap();
        entries.iter().map(|entry| entry.stage).collect()
    }
}

impl ChangeLog for FakeLog {
    fn start(
        &self,
        entry: LogEntry,
        since: SystemTime,
        limit: usize,
    ) -> Result<bool, LogError> {
        if self.fails_to_count || self.fails_to_append {
            return Err(LogError);
        }
        let mut entries = self.entries.lock().unwrap();
        let is_counted = |entry: &&LogEntry| {
            entry.stage == WriteStage::Started && entry.time >= since
        };
        if entries.iter().filter(is_counted).count() >= limit {
            return Ok(false);
        }
        entries.push(entry);
        Ok(true)
    }

    fn append(&self, entry: LogEntry) -> Result<(), LogError> {
        if self.fails_to_append {
            return Err(LogError);
        }
        self.entries.lock().unwrap().push(entry);
        Ok(())
    }
}

/// Stands in for DPAPI: scrambles the bytes.
pub struct FakeCipher;

const SCRAMBLE: u8 = 0x5a;

impl Cipher for FakeCipher {
    fn encrypt(&self, plain: &[u8]) -> Result<Vec<u8>, CipherError> {
        Ok(plain.iter().map(|byte| byte ^ SCRAMBLE).collect())
    }

    fn decrypt(&self, secret: &[u8]) -> Result<Vec<u8>, CipherError> {
        self.encrypt(secret)
    }
}

/// A new folder below `target/`. It is left there, `cargo clean` is the
/// way to remove it.
pub fn new_directory() -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let number = COUNTER.fetch_add(1, Ordering::Relaxed);
    Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("{}-{nanos}-{number}", std::process::id()))
}
