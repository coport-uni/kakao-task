//! The commands of the `kakao-task` program.
//!
//! No message repeats an argument or a server's words. An argument could
//! be a secret typed in the wrong place, or task text.

use std::io::Write;
use std::sync::Arc;

use chrono::NaiveDate;

use crate::api::KakaoClient;
use crate::credentials::{CredentialStore, StoreError};
use crate::error::ApiError;
use crate::login::{AppKey, LoginError, LoginFlow, TASK_SCOPE};
use crate::service::{Action, ChangeLog, Outcome, Refusal, TaskService};
use crate::task::{Task, TaskStatus};
use crate::tokens::now_secs;

/// Changed, or already in the wanted state.
pub const EXIT_OK: u8 = 0;
/// Any error without a code of its own, also a mistyped command.
pub const EXIT_ERROR: u8 = 1;
/// A guard refused the change.
pub const EXIT_REFUSED: u8 = 2;
/// A write was sent, but its result is not known.
pub const EXIT_UNKNOWN: u8 = 3;
/// Only a new login helps.
pub const EXIT_LOGIN_NEEDED: u8 = 4;

const SECS_PER_DAY: u64 = 24 * 60 * 60;
const USAGE: &str = "\
Usage:
  kakao-task login
  kakao-task status
  kakao-task list --from 2026-12-01 --to 2027-01-31
  kakao-task complete --id <task id> --content <text of the task>
  kakao-task reopen --id <task id> --content <text of the task>

Exit codes: 0 done or already so, 1 error, 2 refused by a rule,
3 result unknown, 4 login needed";

/// Everything the commands work with, so that tests can replace it.
pub struct Cli {
    pub store: CredentialStore,
    pub login_flow: LoginFlow,
    pub read_key: Box<dyn Fn() -> Result<AppKey, LoginError>>,
    pub open_browser: Box<dyn Fn(&str) -> bool>,
    pub client: KakaoClient,
    pub log: Arc<dyn ChangeLog>,
}

enum Command<'a> {
    Help,
    Login,
    Status,
    List {
        from: NaiveDate,
        to: NaiveDate,
    },
    Change {
        action: Action,
        task_id: &'a str,
        content: &'a str,
    },
}

/// What a command prints and its exit code.
struct Report {
    text: String,
    exit_code: u8,
}

impl Report {
    fn new(exit_code: u8, text: impl Into<String>) -> Self {
        let text = text.into();
        Self { text, exit_code }
    }
}

impl Cli {
    /// Runs one command and returns the exit code. Results go to `out`,
    /// everything else to `err`.
    pub fn run(
        self,
        args: &[String],
        out: &mut dyn Write,
        err: &mut dyn Write,
    ) -> u8 {
        let report = match parse(args) {
            None => Report::new(EXIT_ERROR, USAGE),
            Some(Command::Help) => Report::new(EXIT_OK, USAGE),
            Some(Command::Login) => self.log_in(err),
            Some(Command::Status) => self.show_status(),
            Some(Command::List { from, to }) => self.list(from, to),
            Some(Command::Change {
                action,
                task_id,
                content,
            }) => self.change(action, task_id, content),
        };
        // The exit code must tell what happened to the task, even if
        // nobody reads the text any more.
        let _ = if report.exit_code == EXIT_OK {
            writeln!(out, "{}", report.text)
        } else {
            writeln!(err, "{}", report.text)
        };
        report.exit_code
    }

    fn log_in(&self, err: &mut dyn Write) -> Report {
        let mut log_in = || {
            let key = (self.read_key)()?;
            let _ = writeln!(err, "Continue in the browser.");
            self.login_flow
                .run(&key, |address| (self.open_browser)(address))
        };
        let credentials = match log_in() {
            Ok(credentials) => credentials,
            Err(error) => {
                return Report::new(EXIT_ERROR, format!("Error: {error}."))
            }
        };
        let result =
            self.store.lock().and_then(|store| store.save(&credentials));
        match result {
            Ok(()) => Report::new(EXIT_OK, "Logged in."),
            Err(_) => Report::new(
                EXIT_ERROR,
                "Error: the login worked but could not be stored.",
            ),
        }
    }

    /// Reads the stored login only. It asks Kakao nothing, so a login
    /// that was withdrawn there still looks valid here.
    fn show_status(&self) -> Report {
        let credentials = match self.store.load() {
            Ok(credentials) => credentials,
            Err(error) => {
                let exit_code = match error {
                    StoreError::Missing | StoreError::Damaged => {
                        EXIT_LOGIN_NEEDED
                    }
                    StoreError::Unavailable => EXIT_ERROR,
                };
                return Report::new(
                    exit_code,
                    format!("Logged in: no, {error}."),
                );
            }
        };
        let is_granted = credentials.scopes.iter().any(|s| s == TASK_SCOPE);
        let secs_left =
            credentials.refresh_expires_at.saturating_sub(now_secs());
        let is_valid = secs_left > 0;
        let to_word = |is_so| if is_so { "yes" } else { "no" };
        let text = format!(
            "Logged in: {}\nTask scope granted: {}\nDays left: {}",
            to_word(is_valid),
            to_word(is_granted),
            secs_left / SECS_PER_DAY,
        );
        let exit_code = if is_valid && is_granted {
            EXIT_OK
        } else {
            EXIT_LOGIN_NEEDED
        };
        Report::new(exit_code, text)
    }

    fn list(&self, from: NaiveDate, to: NaiveDate) -> Report {
        let tasks = match self.client.list_tasks(from, to) {
            Ok(tasks) => tasks,
            Err(error) => return report_api_error(error),
        };
        let undated = tasks.iter().filter(|t| t.due_info.is_none()).count();
        let mut text = String::new();
        for task in &tasks {
            text.push_str(&describe_task(task));
            text.push('\n');
        }
        text.push_str(&format!(
            "Tasks: {}, without a due date: {undated}",
            tasks.len()
        ));
        Report::new(EXIT_OK, text)
    }

    fn change(self, action: Action, task_id: &str, content: &str) -> Report {
        let service = TaskService::new(self.client, self.log);
        let outcome = match service.change_task(action, task_id, content) {
            Ok(outcome) => outcome,
            Err(error) => return report_api_error(error),
        };
        let exit_code = match outcome {
            Outcome::Changed | Outcome::AlreadyInState => EXIT_OK,
            Outcome::Refused(_) => EXIT_REFUSED,
            Outcome::Unknown => EXIT_UNKNOWN,
        };
        let name = outcome.name(action);
        Report::new(exit_code, format!("{name}: {}.", explain(outcome)))
    }
}

/// Returns `None` for anything but a complete, known command.
fn parse(args: &[String]) -> Option<Command<'_>> {
    let (name, options) = args.split_first()?;
    let change = |action| {
        let [task_id, content] = read_options(options, ["--id", "--content"])?;
        Some(Command::Change {
            action,
            task_id,
            content,
        })
    };
    match name.as_str() {
        "--help" | "-h" | "help" => Some(Command::Help),
        "login" if options.is_empty() => Some(Command::Login),
        "status" if options.is_empty() => Some(Command::Status),
        "list" => {
            let dates = read_options(options, ["--from", "--to"])?;
            let [from, to] = dates
                .map(|date| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok());
            Some(Command::List {
                from: from?,
                to: to?,
            })
        }
        "complete" => change(Action::Complete),
        "reopen" => change(Action::Reopen),
        _ => None,
    }
}

/// Reads two options that must both be given, in either order.
fn read_options<'a>(
    args: &'a [String],
    names: [&str; 2],
) -> Option<[&'a str; 2]> {
    let [first_name, first, second_name, second] = args else {
        return None;
    };
    let given = [first_name.as_str(), second_name.as_str()];
    if given == names {
        Some([first, second])
    } else if given == [names[1], names[0]] {
        Some([second, first])
    } else {
        None
    }
}

fn report_api_error(error: ApiError) -> Report {
    let exit_code = match error {
        ApiError::LoginRequired
        | ApiError::StorageFailed
        | ApiError::ScopeMissing => EXIT_LOGIN_NEEDED,
        _ => EXIT_ERROR,
    };
    Report::new(exit_code, format!("Error: {error}."))
}

/// One line with tabs: status, due date, id, text.
fn describe_task(task: &Task) -> String {
    let status = match task.status {
        TaskStatus::Scheduled => "scheduled",
        TaskStatus::Delayed => "delayed",
        TaskStatus::Completed => "completed",
        TaskStatus::Unknown => "unknown",
    };
    let due_date = task.due_info.as_ref().map_or("-", |due| &due.due_date);
    [status, due_date, &task.task_id, &task.content]
        .map(escape_controls)
        .join("\t")
}

/// Shows control characters as text. Others can write tasks too, and a
/// terminal would obey such characters.
fn escape_controls(text: &str) -> String {
    let mut escaped = String::new();
    for character in text.chars() {
        if character.is_control() {
            escaped.extend(character.escape_default());
        } else {
            escaped.push(character);
        }
    }
    escaped
}

fn explain(outcome: Outcome) -> &'static str {
    let refusal = match outcome {
        Outcome::Changed => return "the task has the new state",
        Outcome::AlreadyInState => return "nothing was sent",
        Outcome::Unknown => {
            return "the change was sent but not seen, look in KakaoTalk \
                    before you try again"
        }
        Outcome::Refused(refusal) => refusal,
    };
    match refusal {
        Refusal::TaskNotFound => "Kakao returned no task with this id",
        Refusal::ContentMismatch => "the text is not the text of this task",
        Refusal::TestTasksOnly => "only test tasks can be changed for now",
        Refusal::NotAuthorized => "Kakao does not allow a change",
        Refusal::RecurringTask => "repeating tasks are left alone",
        Refusal::UnknownStatus => "the task has a status not known here",
        Refusal::WriteLimit => "too many changes within an hour",
        Refusal::LogUnavailable => {
            "changes.jsonl cannot be read or written, nothing was sent"
        }
    }
}
