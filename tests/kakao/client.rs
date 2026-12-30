//! Checks A1, A2 and A7: listing and errors.

use std::sync::Arc;

use chrono::{Days, NaiveDate};
use kakao_task::api::KakaoClient;
use kakao_task::error::ApiError;
use kakao_task::task::Task;
use serde_json::json;

use crate::server::{FakeKakao, Reply};
use crate::support::{
    client, page, task, FakeTokens, FIRST_TOKEN, PATIENT, SECOND_TOKEN,
};

const LONGEST_WINDOW_DAYS: i64 = 31;
const SERVER_MESSAGE: &str = "invented server message";

fn day(text: &str) -> NaiveDate {
    NaiveDate::parse_from_str(text, "%Y%m%d").unwrap()
}

fn ids(tasks: &[Task]) -> Vec<&str> {
    tasks.iter().map(|task| task.task_id.as_str()).collect()
}

#[test]
fn a1_long_range_is_split_without_a_gap() {
    let server = FakeKakao::start(|_| Reply::Json(200, page(&[], false)));
    let from = day("20261201");
    let to = from + Days::new(70 - 1);

    client(&server, PATIENT).list_tasks(from, to).ok().unwrap();

    let windows: Vec<_> = server
        .requests()
        .iter()
        .map(|r| (day(&r.values["from"]), day(&r.values["to"])))
        .collect();
    assert_eq!(windows.len(), 3);
    assert_eq!(windows[0].0, from);
    assert_eq!(windows[2].1, to);
    for (start, end) in &windows {
        assert!((*end - *start).num_days() < LONGEST_WINDOW_DAYS);
    }
    // The shared border day covers a `to` that Kakao might leave out.
    for pair in windows.windows(2) {
        assert_eq!(pair[1].0, pair[0].1);
    }
    assert!(server
        .requests()
        .iter()
        .all(|r| r.values["task_status"] == "ALL"));
}

#[test]
fn a1_single_day_needs_one_window() {
    let server = FakeKakao::start(|_| Reply::Json(200, page(&[], false)));
    let date = day("20261201");
    client(&server, PATIENT)
        .list_tasks(date, date)
        .ok()
        .unwrap();
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn a1_bad_range_sends_nothing() {
    let server = FakeKakao::start(|_| Reply::Json(200, page(&[], false)));
    let client = client(&server, PATIENT);
    for (from, to) in [("20261202", "20261201"), ("20261201", "20361201")] {
        let error = client.list_tasks(day(from), day(to)).err();
        assert_eq!(error, Some(ApiError::InvalidRange));
    }
    assert!(server.requests().is_empty());
}

#[test]
fn a2_pages_and_windows_give_each_task_once() {
    let server = FakeKakao::start(|request| {
        let undated = task("undated", "Water the plants", "SCHEDULED");
        let is_first_window = request.values["from"] == "20261201";
        let reply = match (is_first_window, &*request.values["offset"]) {
            (true, "0") => {
                page(&[undated, task("a", "Buy tea", "DELAYED")], true)
            }
            (true, "2") => page(&[task("b", "Buy milk", "COMPLETED")], false),
            (false, "0") => {
                page(&[undated, task("c", "Buy jam", "NEW_STATE")], false)
            }
            other => panic!("unexpected request {other:?}"),
        };
        Reply::Json(200, reply)
    });
    let tasks = client(&server, PATIENT)
        .list_tasks(day("20261201"), day("20270115"))
        .ok()
        .unwrap();
    assert_eq!(ids(&tasks), ["undated", "a", "b", "c"]);
}

#[test]
fn a2_endless_pages_are_an_error() {
    let full = || page(&[task("a", "Buy tea", "SCHEDULED")], true);
    let empty = || page(&[], true);
    let servers = [
        FakeKakao::start(move |_| Reply::Json(200, full())),
        FakeKakao::start(move |_| Reply::Json(200, empty())),
    ];
    for server in servers {
        let date = day("20261201");
        let result = client(&server, PATIENT).list_tasks(date, date);
        assert_eq!(result.err(), Some(ApiError::EndlessPaging));
    }
}

/// Lists one day against a server that fails with `code` every time, and
/// returns the error with the tokens used and the tokens refused.
fn fail_with(status: u16, code: i64) -> (ApiError, Vec<String>, Vec<String>) {
    let server = FakeKakao::start(move |_| {
        Reply::Json(status, json!({ "code": code, "msg": SERVER_MESSAGE }))
    });
    let tokens = Arc::new(FakeTokens::default());
    let client = KakaoClient::with_base_url(
        &server.base_url,
        PATIENT,
        Arc::clone(&tokens) as _,
    );
    let date = day("20261201");
    let error = client.list_tasks(date, date).err().unwrap();
    let used = server.requests().into_iter().map(|r| r.token).collect();
    let refused = tokens.refused.lock().unwrap().clone();
    (error, used, refused)
}

#[test]
fn a7_refused_token_is_refreshed_once() {
    let (error, used, refused) = fail_with(401, -401);
    assert_eq!(error, ApiError::LoginRequired);
    assert_eq!(used, [FIRST_TOKEN, SECOND_TOKEN]);
    assert_eq!(refused, [FIRST_TOKEN]);
}

#[test]
fn a7_refreshed_token_continues_the_call() {
    let server = FakeKakao::start(|request| {
        if request.token == SECOND_TOKEN {
            Reply::Json(200, page(&[task("a", "Tea", "SCHEDULED")], false))
        } else {
            Reply::Json(401, json!({ "code": -401 }))
        }
    });
    let found = client(&server, PATIENT).read_task("a").ok().unwrap();
    assert!(found.is_some());
}

#[test]
fn a7_other_codes_stop_at_once() {
    let cases = [
        (403, -402, ApiError::ScopeMissing),
        (403, -5, ApiError::PermissionMissing),
        (400, -10, ApiError::QuotaExceeded),
        (400, -2, ApiError::Rejected { code: -2 }),
        (500, -1, ApiError::UnexpectedStatus { status: 500 }),
    ];
    for (status, code, expected) in cases {
        let (error, used, refused) = fail_with(status, code);
        assert_eq!(error, expected);
        assert_eq!(used.len(), 1);
        assert!(refused.is_empty());
        assert!(!error.to_string().contains(SERVER_MESSAGE));
        assert!(!format!("{error:?}").contains(SERVER_MESSAGE));
    }
}
