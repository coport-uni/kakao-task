//! Checks A3 to A6 and A8: completing and reopening behind the guards.

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use kakao_task::error::ApiError;
use kakao_task::service::{
    Action, LogEntry, Outcome, Refusal, TaskService, WriteStage,
};
use serde_json::{json, Value};

use crate::server::{FakeKakao, Reply};
use crate::support::{client, page, task, FakeLog, PATIENT};

const ID: &str = "task-1";
const TEXT: &str = "[kakao-task test] Buy tea";
const WRITE_LIMIT: usize = 10;
const SHORT_TIMEOUT: Duration = Duration::from_millis(500);
const LATE: Duration = Duration::from_millis(1500);
const MINUTE: Duration = Duration::from_secs(60);

fn change(
    server: &FakeKakao,
    log: &Arc<FakeLog>,
    action: Action,
    timeout: Duration,
) -> Result<Outcome, ApiError> {
    TaskService::new(client(server, timeout), Arc::clone(log) as _)
        .change_task(action, ID, TEXT)
}

/// Answers every read with `stored`.
fn serve_task(stored: Value) -> FakeKakao {
    FakeKakao::start(move |_| {
        Reply::Json(200, page(std::slice::from_ref(&stored), false))
    })
}

/// Plays a task that changes with a write, answered by `reply_to_write`.
/// With `is_applied` false Kakao ignores the write.
fn serve_write(
    status: &'static str,
    is_applied: bool,
    reply_to_write: fn() -> Reply,
) -> FakeKakao {
    let status = Mutex::new(status);
    FakeKakao::start(move |request| {
        let mut status = status.lock().unwrap();
        if request.method == "GET" {
            return Reply::Json(200, page(&[task(ID, TEXT, *status)], false));
        }
        if is_applied {
            let is_complete = request.values["complete"] == "true";
            *status = if is_complete { "COMPLETED" } else { "DELAYED" };
        }
        reply_to_write()
    })
}

fn accept() -> Reply {
    Reply::Json(200, json!({ "task_id": ID }))
}

#[test]
fn a3_change_is_read_written_and_confirmed() {
    let cases = [
        (Action::Complete, "SCHEDULED", "true"),
        (Action::Complete, "DELAYED", "true"),
        (Action::Reopen, "COMPLETED", "false"),
    ];
    for (action, status, complete) in cases {
        let server = serve_write(status, true, accept);
        let log = Arc::new(FakeLog::default());
        let outcome = change(&server, &log, action, PATIENT);

        assert_eq!(outcome, Ok(Outcome::Changed));
        assert_eq!(server.methods(), ["GET", "POST", "GET"]);
        let write = &server.requests()[1];
        assert_eq!(write.path, "/v1/api/calendar/complete/task");
        assert_eq!(write.values["task_id"], ID);
        assert_eq!(write.values["complete"], complete);
        let stages = [WriteStage::Started, WriteStage::Confirmed];
        assert_eq!(log.stages(), stages);
    }
}

#[test]
fn a3_ignored_write_is_not_reported_as_done() {
    let server = serve_write("SCHEDULED", false, accept);
    let log = Arc::new(FakeLog::default());
    let outcome = change(&server, &log, Action::Complete, PATIENT);
    assert_eq!(outcome, Ok(Outcome::Unknown));
    let stages = [WriteStage::Started, WriteStage::Unconfirmed];
    assert_eq!(log.stages(), stages);
}

#[test]
fn a4_unsafe_tasks_are_refused_without_a_write() {
    let with = |name: &str, value: Value| {
        let mut changed = task(ID, TEXT, "SCHEDULED");
        changed[name] = value;
        changed
    };
    let recurring = json!({
        "due_date": "20261201",
        "recur": { "rrule": "FREQ=DAILY;" },
    });
    let mut unmarked = with("authorized", json!(true));
    unmarked.as_object_mut().unwrap().remove("authorized");
    let cases = [
        (with("content", json!("Other")), Refusal::ContentMismatch),
        (with("authorized", json!(false)), Refusal::NotAuthorized),
        (unmarked, Refusal::NotAuthorized),
        (with("due_info", recurring), Refusal::RecurringTask),
        (with("status", json!("NEW_STATE")), Refusal::UnknownStatus),
        (with("task_id", json!("task-2")), Refusal::TaskNotFound),
    ];
    for (stored, refusal) in cases {
        let server = serve_task(stored);
        for action in [Action::Complete, Action::Reopen] {
            let log = Arc::new(FakeLog::default());
            let outcome = change(&server, &log, action, PATIENT);
            assert_eq!(outcome, Ok(Outcome::Refused(refusal)));
        }
        assert_eq!(server.methods(), ["GET", "GET"]);
    }
}

#[test]
fn a4_missing_and_real_tasks_are_refused_without_a_write() {
    let real_text = "Buy tea";
    let cases = [
        (page(&[], false), Refusal::TaskNotFound),
        (
            page(&[task(ID, real_text, "SCHEDULED")], false),
            Refusal::TestTasksOnly,
        ),
    ];
    for (reply, refusal) in cases {
        let server = FakeKakao::start(move |_| Reply::Json(200, reply.clone()));
        let log = Arc::new(FakeLog::default());
        let outcome = TaskService::new(client(&server, PATIENT), log)
            .change_task(Action::Complete, ID, real_text);
        assert_eq!(outcome, Ok(Outcome::Refused(refusal)));
        assert_eq!(server.methods(), ["GET"]);
    }
}

#[test]
fn a5_task_in_the_wanted_state_is_left_alone() {
    let cases = [
        (Action::Complete, "COMPLETED"),
        (Action::Reopen, "SCHEDULED"),
        (Action::Reopen, "DELAYED"),
    ];
    for (action, status) in cases {
        let server = serve_task(task(ID, TEXT, status));
        let log = Arc::new(FakeLog::default());
        let outcome = change(&server, &log, action, PATIENT);
        assert_eq!(outcome, Ok(Outcome::AlreadyInState));
        assert_eq!(server.methods(), ["GET"]);
        assert!(log.stages().is_empty());
    }
}

#[test]
fn a6_unclear_write_is_read_and_never_repeated() {
    let failures: [fn() -> Reply; 3] = [
        || Reply::Hangup,
        || Reply::Late(LATE, json!({ "task_id": ID })),
        || Reply::Json(500, json!({ "code": -1 })),
    ];
    for reply in failures {
        for (is_applied, expected) in
            [(true, Outcome::Changed), (false, Outcome::Unknown)]
        {
            let server = serve_write("SCHEDULED", is_applied, reply);
            let log = Arc::new(FakeLog::default());
            let outcome =
                change(&server, &log, Action::Complete, SHORT_TIMEOUT);
            assert_eq!(outcome, Ok(expected));
            assert_eq!(server.methods(), ["GET", "POST", "GET"]);
        }
    }
}

#[test]
fn a6_failed_read_after_a_write_is_unknown() {
    let has_written = Mutex::new(false);
    let server = FakeKakao::start(move |request| {
        let mut has_written = has_written.lock().unwrap();
        *has_written |= request.method == "POST";
        if *has_written {
            return Reply::Hangup;
        }
        Reply::Json(200, page(&[task(ID, TEXT, "SCHEDULED")], false))
    });
    let log = Arc::new(FakeLog::default());
    let outcome = change(&server, &log, Action::Complete, PATIENT);
    assert_eq!(outcome, Ok(Outcome::Unknown));
    assert_eq!(server.methods(), ["GET", "POST", "GET"]);
}

#[test]
fn a7_rejected_write_is_an_error() {
    let reject = || Reply::Json(403, json!({ "code": -5 }));
    let server = serve_write("SCHEDULED", false, reject);
    let log = Arc::new(FakeLog::default());
    let outcome = change(&server, &log, Action::Complete, PATIENT);
    assert_eq!(outcome, Err(ApiError::PermissionMissing));
    assert_eq!(server.methods(), ["GET", "POST"]);
    assert_eq!(log.stages(), [WriteStage::Started, WriteStage::Failed]);
}

/// A log with ten writes, all of them `age` old.
fn full_log(age: Duration) -> Arc<FakeLog> {
    let entry = LogEntry {
        time: SystemTime::now() - age,
        action: Action::Complete,
        task_id: "earlier".to_owned(),
        stage: WriteStage::Started,
    };
    Arc::new(FakeLog {
        entries: Mutex::new(vec![entry; WRITE_LIMIT]),
        ..FakeLog::default()
    })
}

#[test]
fn a8_eleventh_write_within_an_hour_is_refused() {
    let server = serve_write("SCHEDULED", true, accept);
    let log = full_log(59 * MINUTE);
    let outcome = change(&server, &log, Action::Complete, PATIENT);
    assert_eq!(outcome, Ok(Outcome::Refused(Refusal::WriteLimit)));
    assert_eq!(server.methods(), ["GET"]);
}

#[test]
fn a8_tenth_write_and_old_writes_are_fine() {
    let nine_recent = full_log(59 * MINUTE);
    nine_recent.entries.lock().unwrap().pop();
    for log in [nine_recent, full_log(61 * MINUTE)] {
        let server = serve_write("SCHEDULED", true, accept);
        let outcome = change(&server, &log, Action::Complete, PATIENT);
        assert_eq!(outcome, Ok(Outcome::Changed));
    }
}

#[test]
fn a8_broken_log_stops_every_write() {
    let broken_logs = [
        FakeLog {
            fails_to_count: true,
            ..FakeLog::default()
        },
        FakeLog {
            fails_to_append: true,
            ..FakeLog::default()
        },
    ];
    for log in broken_logs {
        let server = serve_write("SCHEDULED", true, accept);
        let outcome =
            change(&server, &Arc::new(log), Action::Complete, PATIENT);
        assert_eq!(outcome, Ok(Outcome::Refused(Refusal::LogUnavailable)));
        assert_eq!(server.methods(), ["GET"]);
    }
}
