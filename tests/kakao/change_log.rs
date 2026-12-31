//! Feature F8: the change log file, which also carries the write limit.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime};

use kakao_task::change_log::FileChangeLog;
use kakao_task::service::{
    Action, ChangeLog, LogEntry, LogError, Outcome, Refusal, TaskService,
    WriteStage,
};
use serde_json::Value;

use crate::server::{FakeKakao, Reply};
use crate::support::{client, new_directory, page, task, PATIENT};

const HOUR: Duration = Duration::from_secs(60 * 60);
const MINUTE: Duration = Duration::from_secs(60);
const LIMIT: usize = 10;
/// Long enough for a thread to reach the lock.
const PAUSE: Duration = Duration::from_millis(300);
const TEXT: &str = "[kakao-task test] Buy tea";

fn entry(time: SystemTime, stage: WriteStage) -> LogEntry {
    LogEntry {
        time,
        action: Action::Complete,
        task_id: "task-1".to_owned(),
        stage,
    }
}

/// Starts a write now, with a log object of its own like a new process.
fn start(directory: &Path) -> Result<bool, LogError> {
    let now = SystemTime::now();
    FileChangeLog::new(directory.to_owned()).start(
        entry(now, WriteStage::Started),
        now - HOUR,
        LIMIT,
    )
}

fn read_lines(directory: &Path) -> Vec<Value> {
    fs::read_to_string(directory.join("changes.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn f8_limit_holds_across_program_starts() {
    let directory = new_directory();
    let log = FileChangeLog::new(directory.clone());
    let now = SystemTime::now();
    // Neither old writes nor results count.
    for (time, stage) in [
        (now - HOUR - MINUTE, WriteStage::Started),
        (now, WriteStage::Confirmed),
        (now, WriteStage::Unconfirmed),
        (now, WriteStage::Failed),
    ] {
        log.append(entry(time, stage)).unwrap();
    }
    for _ in 0..LIMIT {
        assert_eq!(start(&directory), Ok(true));
    }
    assert_eq!(start(&directory), Ok(false));
    assert_eq!(read_lines(&directory).len(), 4 + LIMIT);
}

#[test]
fn f8_write_waits_for_another_process() {
    let full = new_directory();
    for _ in 0..LIMIT {
        assert_eq!(start(&full), Ok(true));
    }
    let lines = fs::read_to_string(full.join("changes.jsonl")).unwrap();

    // The other process holds the log while it adds the last writes that
    // are allowed. Counting before it is done would miss them.
    let directory = new_directory();
    fs::create_dir_all(&directory).unwrap();
    let mut other = OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(directory.join("changes.jsonl"))
        .unwrap();
    other.lock().unwrap();
    let waiting = thread::spawn(move || start(&directory));
    thread::sleep(PAUSE);
    assert!(!waiting.is_finished());
    other.write_all(lines.as_bytes()).unwrap();
    drop(other);
    assert_eq!(waiting.join().unwrap(), Ok(false));
}

#[test]
fn f8_write_leaves_two_lines_without_task_text() {
    let status = std::sync::Mutex::new("SCHEDULED");
    let server = FakeKakao::start(move |request| {
        let mut status = status.lock().unwrap();
        if request.method == "GET" {
            return Reply::Json(
                200,
                page(&[task("task-1", TEXT, *status)], false),
            );
        }
        *status = "COMPLETED";
        Reply::Json(200, serde_json::json!({ "task_id": "task-1" }))
    });
    let directory = new_directory();
    let log = Arc::new(FileChangeLog::new(directory.clone()));
    let outcome = TaskService::new(client(&server, PATIENT), log).change_task(
        Action::Complete,
        "task-1",
        TEXT,
    );
    assert_eq!(outcome, Ok(Outcome::Changed));

    let lines = read_lines(&directory);
    let results: Vec<_> = lines.iter().map(|line| &line["result"]).collect();
    assert_eq!(results, ["started", "confirmed"]);
    for line in &lines {
        assert_eq!(line.as_object().unwrap().len(), 4);
        assert_eq!(line["action"], "complete");
        assert_eq!(line["task_id"], "task-1");
        assert!(line["time"].as_str().unwrap().ends_with('Z'));
    }
}

#[test]
fn f8_damaged_log_stops_every_write() {
    let cut_off = r#"{"time":"2026-12-31T00:0"#;
    let bad_time =
        r#"{"time":"x","action":"complete","task_id":"1","result":"started"}"#;
    for damage in [cut_off, bad_time, ""] {
        let server = FakeKakao::start(|_| {
            Reply::Json(200, page(&[task("task-1", TEXT, "DELAYED")], false))
        });
        let directory = new_directory();
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("changes.jsonl");
        if damage.is_empty() {
            // A folder in its place cannot be opened as a file.
            fs::create_dir(&path).unwrap();
        } else {
            fs::write(&path, format!("{damage}\n")).unwrap();
        }
        let log = Arc::new(FileChangeLog::new(directory));
        let outcome = TaskService::new(client(&server, PATIENT), log)
            .change_task(Action::Complete, "task-1", TEXT);
        assert_eq!(outcome, Ok(Outcome::Refused(Refusal::LogUnavailable)));
        assert_eq!(server.methods(), ["GET"]);
    }
}
