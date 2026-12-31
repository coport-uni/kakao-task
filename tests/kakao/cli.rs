//! Check A14 and the exit codes: no command and no error shows a secret.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use kakao_task::change_log::FileChangeLog;
use kakao_task::cli::Cli;
use kakao_task::credentials::{CredentialStore, Credentials};
use kakao_task::login::{AppKey, LoginError, LoginFlow};
use kakao_task::tokens::StoredTokens;
use serde_json::{json, Value};

use crate::login::LoginPage;
use crate::server::{FakeKakao, Reply, Request};
use crate::support::{new_directory, page, task, FakeCipher, PATIENT};

/// Part of every value that must not be shown.
const MARKER: &str = "MARKER";
const KEY: &str = "MARKER-key";
const SECRET: &str = "MARKER-secret";
const CODE: &str = "MARKER-code";
const ACCESS: &str = "MARKER-access";
const REFRESH: &str = "MARKER-refresh";
const TEXT: &str = "[kakao-task test] MARKER text";
const SCOPE: &str = "talk_calendar_task";
const DAY_SECS: u64 = 24 * 60 * 60;
const COMPLETE: [&str; 5] = ["complete", "--id", "task-1", "--content", TEXT];
const REOPEN: [&str; 5] = ["reopen", "--content", TEXT, "--id", "task-1"];
const LIST: [&str; 5] = ["list", "--from", "2026-12-01", "--to", "2026-12-31"];
const TOKEN_PATH: &str = "/oauth/token";

type Respond = fn(&Request) -> Reply;

/// How the operator and the browser behave during a login.
#[derive(Clone, Copy, PartialEq)]
enum Operator {
    TypesNothing,
    HasNoBrowser,
    Cancels,
    Agrees,
}

struct Run {
    exit_code: u8,
    /// Everything on both output streams.
    text: String,
}

fn store(directory: &Path) -> CredentialStore {
    CredentialStore::new(directory.to_owned(), Box::new(FakeCipher))
}

/// Runs a command, and checks that it left no secret on the screen or in
/// a file.
fn run(
    server: &FakeKakao,
    directory: &Path,
    operator: Operator,
    args: &[&str],
) -> Run {
    let state = Arc::new(Mutex::new(None));
    let seen_state = Arc::clone(&state);
    let tokens = StoredTokens::with_base_url(
        &server.base_url,
        PATIENT,
        store(directory),
    );
    let cli = Cli {
        store: store(directory),
        login_flow: LoginFlow::with_base_url(
            &server.base_url,
            PATIENT,
            0,
            PATIENT,
        ),
        read_key: Box::new(move || match operator {
            Operator::TypesNothing => Err(LoginError::NoInput),
            _ => Ok(AppKey {
                client_id: KEY.to_owned(),
                client_secret: SECRET.to_owned(),
            }),
        }),
        open_browser: Box::new(move |address| {
            let page = LoginPage::new(address);
            let state = page.state().to_owned();
            *seen_state.lock().unwrap() = Some(state.clone());
            let answer = match operator {
                Operator::Agrees => format!("code={CODE}"),
                Operator::Cancels => "error=access_denied".to_owned(),
                _ => return false,
            };
            thread::spawn(move || {
                page.visit(&format!("/oauth?{answer}&state={state}"))
            });
            true
        }),
        client: kakao_task::api::KakaoClient::with_base_url(
            &server.base_url,
            PATIENT,
            Arc::new(tokens),
        ),
        log: Arc::new(FileChangeLog::new(directory.to_owned())),
    };
    let args: Vec<_> = args.iter().map(|arg| arg.to_string()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let exit_code = cli.run(&args, &mut out, &mut err);
    out.extend(err);
    let text = String::from_utf8(out).unwrap();
    assert!(!text.is_empty());
    assert_clean(&text, "output");
    if let Some(state) = &*state.lock().unwrap() {
        assert!(!text.contains(state));
    }
    assert_clean_files(directory);
    Run { exit_code, text }
}

fn assert_clean(text: &str, place: &str) {
    assert!(!text.contains(MARKER), "a secret is in the {place}");
}

fn assert_clean_files(directory: &Path) {
    let Ok(files) = fs::read_dir(directory) else {
        return;
    };
    for path in files.map(|file| file.unwrap().path()) {
        let content = fs::read(&path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy();
        assert_clean(&String::from_utf8_lossy(&content), &name);
    }
}

fn save_login(store: &CredentialStore, days_left: u64, scope: &str) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let credentials = Credentials {
        client_id: KEY.to_owned(),
        client_secret: SECRET.to_owned(),
        access_token: ACCESS.to_owned(),
        access_expires_at: now.as_secs() + DAY_SECS,
        refresh_token: REFRESH.to_owned(),
        // The extra minute keeps the number of whole days stable.
        refresh_expires_at: match days_left {
            0 => now.as_secs(),
            days => now.as_secs() + days * DAY_SECS + 60,
        },
        scopes: vec![scope.to_owned()],
    };
    store.lock().unwrap().save(&credentials).unwrap();
}

/// Makes a folder with a login in it.
fn logged_in() -> std::path::PathBuf {
    let directory = new_directory();
    save_login(&store(&directory), 30, SCOPE);
    directory
}

fn token_reply() -> Value {
    json!({
        "access_token": ACCESS,
        "expires_in": 21600,
        "refresh_token": REFRESH,
        "refresh_token_expires_in": 60 * DAY_SECS + 60,
        "scope": SCOPE,
    })
}

/// Plays Kakao with one task, whose state a write changes.
fn serve(status: &'static str, text: &'static str) -> FakeKakao {
    let status = Mutex::new(status);
    FakeKakao::start(move |request: &Request| {
        let mut status = status.lock().unwrap();
        if request.path == TOKEN_PATH {
            return Reply::Json(200, token_reply());
        }
        if request.method == "GET" {
            let tasks = [task("task-1", text, *status)];
            return Reply::Json(200, page(&tasks, false));
        }
        let is_complete = request.values["complete"] == "true";
        *status = if is_complete { "COMPLETED" } else { "DELAYED" };
        Reply::Json(200, json!({ "task_id": "task-1" }))
    })
}

#[test]
fn a14_every_command_works_without_showing_a_secret() {
    let server = serve("DELAYED", TEXT);
    let directory = new_directory();
    let run = |args: &[&str]| run(&server, &directory, Operator::Agrees, args);
    assert_eq!(run(&["status"]).exit_code, 4);
    assert_eq!(run(&COMPLETE).exit_code, 4);
    assert_eq!(run(&["login"]).exit_code, 0);
    let status = run(&["status"]);
    assert_eq!(status.exit_code, 0);
    assert!(status.text.contains("Days left: 60"));
    for (args, name) in [
        (COMPLETE, "ok"),
        (COMPLETE, "already_done"),
        (REOPEN, "ok"),
        (REOPEN, "already_open"),
    ] {
        let result = run(&args);
        assert_eq!(result.exit_code, 0);
        assert!(result.text.starts_with(&format!("{name}: ")));
    }

    // The secrets really were in use.
    let requests = server.requests();
    let login = &requests[0].values;
    assert_eq!(login["client_id"], KEY);
    assert_eq!(login["client_secret"], SECRET);
    assert_eq!(login["code"], CODE);
    assert!(requests[1..].iter().all(|request| request.token == ACCESS));
    let saved = store(&directory).load().ok().unwrap();
    assert_eq!(saved.refresh_token, REFRESH);
}

#[test]
fn a14_failed_logins_show_no_secret() {
    let refused =
        json!({ "error": "invalid_client", "error_description": SECRET });
    let mut other_scope = token_reply();
    other_scope["scope"] = json!(MARKER);
    let bad_shape = json!({ "access_token": [ACCESS] });
    let cases = [
        (Operator::TypesNothing, 200, token_reply()),
        (Operator::HasNoBrowser, 200, token_reply()),
        (Operator::Cancels, 200, token_reply()),
        (Operator::Agrees, 401, refused),
        (Operator::Agrees, 500, json!(SECRET)),
        (Operator::Agrees, 200, bad_shape),
        (Operator::Agrees, 200, other_scope),
    ];
    for (operator, status, reply) in cases {
        let server =
            FakeKakao::start(move |_| Reply::Json(status, reply.clone()));
        let directory = new_directory();
        let result = run(&server, &directory, operator, &["login"]);
        assert_eq!(result.exit_code, 1);
        assert!(store(&directory).load().is_err());
    }

    // A file in the folder's place makes storing fail.
    let directory = new_directory();
    fs::write(&directory, "").unwrap();
    let server = serve("DELAYED", TEXT);
    let result = run(&server, &directory, Operator::Agrees, &["login"]);
    assert_eq!(result.exit_code, 1);
    assert!(result.text.contains("could not be stored"));
}

#[test]
fn a14_kakao_errors_show_no_secret() {
    // The status, Kakao's code and the exit code of our program.
    let cases = [
        (401, -401, 4),
        (403, -402, 4),
        (403, -5, 1),
        (400, -10, 1),
        (400, -2, 1),
        (500, -1, 1),
        (200, 0, 1),
    ];
    for (status, code, exit_code) in cases {
        let error = json!({ "code": code, "msg": format!("{ACCESS} {TEXT}") });
        let server = FakeKakao::start(move |request| match &*request.path {
            TOKEN_PATH => Reply::Json(200, token_reply()),
            _ => Reply::Json(status, error.clone()),
        });
        for args in [LIST, COMPLETE] {
            let result = run(&server, &logged_in(), Operator::Agrees, &args);
            assert_eq!(result.exit_code, exit_code, "code {code}");
            assert!(result.text.starts_with("Error: "));
        }
        assert!(server.methods().iter().any(|method| method == "GET"));
    }
    let server = FakeKakao::start(|_| Reply::Hangup);
    let result = run(&server, &logged_in(), Operator::Agrees, &LIST);
    assert_eq!(result.exit_code, 1);
}

#[test]
fn a14_failed_and_refused_writes_show_no_secret() {
    let refused =
        |_: &Request| Reply::Json(400, json!({ "code": -10, "msg": ACCESS }));
    let no_answer = |_: &Request| Reply::Hangup;
    let cases: [(Respond, u8, &str, &str); 2] = [
        (refused, 1, "Error: ", "failed"),
        (no_answer, 3, "outcome_unknown: ", "unconfirmed"),
    ];
    for (reply_to_write, exit_code, start, log_end) in cases {
        let server = FakeKakao::start(move |request| {
            if request.method == "GET" {
                let tasks = [task("task-1", TEXT, "DELAYED")];
                return Reply::Json(200, page(&tasks, false));
            }
            reply_to_write(request)
        });
        let directory = logged_in();
        let result = run(&server, &directory, Operator::Agrees, &COMPLETE);
        assert_eq!(result.exit_code, exit_code);
        assert!(result.text.starts_with(start));
        let log = fs::read_to_string(directory.join("changes.jsonl")).unwrap();
        assert_eq!(log.lines().count(), 2);
        assert!(log.lines().last().unwrap().contains(log_end));
    }

    let server = serve("DELAYED", "[kakao-task test] MARKER other");
    let result = run(&server, &logged_in(), Operator::Agrees, &COMPLETE);
    assert_eq!(result.exit_code, 2);
    assert!(result.text.starts_with("content_mismatch: "));
    assert_eq!(server.methods(), ["GET"]);
}

#[test]
fn a14_mistyped_commands_repeat_no_argument() {
    let server = serve("DELAYED", TEXT);
    let cases: [&[&str]; 9] = [
        &[],
        &[SECRET],
        &["login", SECRET],
        &["status", SECRET],
        &["list", "--from", MARKER, "--to", "2026-12-31"],
        &["list", "--from", "2026-12-01"],
        &["complete", "--id", MARKER],
        &["complete", "--id", MARKER, "--id", MARKER],
        &["reopen", "--id", "task-1", "--text", TEXT],
    ];
    for args in cases {
        let result = run(&server, &logged_in(), Operator::Agrees, args);
        assert_eq!(result.exit_code, 1);
        assert!(result.text.starts_with("Usage:"));
    }
    assert!(server.requests().is_empty());
}

#[test]
fn f4_status_tells_when_a_login_is_needed() {
    let server = serve("DELAYED", TEXT);
    let cases = [(30, SCOPE, 0), (0, SCOPE, 4), (30, "profile", 4)];
    for (days_left, scope, exit_code) in cases {
        let directory = new_directory();
        save_login(&store(&directory), days_left, scope);
        let result = run(&server, &directory, Operator::Agrees, &["status"]);
        assert_eq!(result.exit_code, exit_code);
        let days = format!("Days left: {days_left}\n");
        assert!(result.text.ends_with(&days));
    }
    let directory = logged_in();
    fs::write(directory.join("credentials.bin"), "damaged").unwrap();
    for args in [&["status"][..], &LIST] {
        let result = run(&server, &directory, Operator::Agrees, args);
        assert_eq!(result.exit_code, 4);
    }
    assert!(server.requests().is_empty());
}

#[test]
fn f5_list_shows_one_line_per_task() {
    let server = FakeKakao::start(|_| {
        let mut dated = task("task-1", "Buy tea", "DELAYED");
        dated["due_info"] = json!({ "due_date": "20261224" });
        let undated = task("task-3", "Read", "SCHEDULED");
        // Moves the cursor up, to hide the line above.
        let hostile = task("task-2", "Call\n\u{1b}[1A", "COMPLETED");
        Reply::Json(200, page(&[dated, hostile, undated], false))
    });
    let result = run(&server, &logged_in(), Operator::Agrees, &LIST);
    assert_eq!(result.exit_code, 0);
    let expected = "delayed\t20261224\ttask-1\tBuy tea\n\
                    completed\t-\ttask-2\tCall\\n\\u{1b}[1A\n\
                    scheduled\t-\ttask-3\tRead\n\
                    Tasks: 3, without a due date: 2\n";
    assert_eq!(result.text, expected);
}

/// Runs the finished program. Only commands that ask Kakao nothing are
/// used, because it knows the real server only.
#[cfg(windows)]
#[test]
fn a14_program_uses_the_windows_storage() {
    use std::process::Command;

    use kakao_task::dpapi::DpapiCipher;

    let base = new_directory();
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_kakao-task"))
            .args(args)
            .env("LOCALAPPDATA", &base)
            .output()
            .unwrap();
        let text = [output.stdout, output.stderr].concat();
        let text = String::from_utf8(text).unwrap();
        assert_clean(&text, "output");
        (output.status.code(), text)
    };
    assert_eq!(run(&["status"]).0, Some(4));
    assert_eq!(run(&COMPLETE).0, Some(4));
    assert_eq!(run(&["login", SECRET]).0, Some(1));

    let directory = base.join("kakao-task");
    let store = CredentialStore::new(directory.clone(), Box::new(DpapiCipher));
    save_login(&store, 30, SCOPE);
    let (exit_code, text) = run(&["status"]);
    assert_eq!(exit_code, Some(0));
    assert!(text.contains("Days left: 30"));
    assert_clean_files(&directory);
}
