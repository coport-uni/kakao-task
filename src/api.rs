//! Client for the three Kakao task calls the program uses.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use chrono::{Days, NaiveDate};
use serde::de::DeserializeOwned;
use serde::Deserialize;

use crate::error::ApiError;
use crate::task::Task;

const OFFICIAL_BASE_URL: &str = "https://kapi.kakao.com";
const LOOPBACK_PREFIX: &str = "http://127.0.0.1:";
const TASKS_PATH: &str = "/v1/api/calendar/tasks";
const COMPLETE_PATH: &str = "/v1/api/calendar/complete/task";

const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// Kakao allows `to` within 31 days of `from`. 30 days of distance make
/// 31 calendar days, which is valid however Kakao counts them.
const WINDOW_STEP_DAYS: u64 = 30;
/// Keeps a mistyped year from using up the request allowance.
const MAX_RANGE_DAYS: i64 = 366;
const PAGE_LIMIT: usize = 1000;
/// Far above any personal task list, only there to end a faulty loop.
const MAX_PAGES: usize = 50;

/// Supplies access tokens, so that the client needs no knowledge of how
/// they are stored.
pub trait TokenSource {
    /// Returns the current access token.
    fn access_token(&self) -> Result<String, ApiError>;

    /// Returns a new token after Kakao refused `rejected`. Knowing the
    /// refused token lets an implementation see that another process has
    /// already replaced it.
    fn refresh(&self, rejected: &str) -> Result<String, ApiError>;
}

/// Talks to the Kakao REST API.
pub struct KakaoClient {
    agent: ureq::Agent,
    base_url: String,
    tokens: Arc<dyn TokenSource>,
}

#[derive(Clone, Copy)]
enum Request<'a> {
    Get(&'a [(&'a str, &'a str)]),
    Complete(&'a [(&'a str, &'a str)]),
}

#[derive(Deserialize)]
struct TaskPage {
    tasks: Vec<Task>,
    #[serde(default)]
    has_next: bool,
}

#[derive(Deserialize)]
struct CompleteReply {
    task_id: String,
}

#[derive(Deserialize)]
struct ErrorReply {
    code: Option<i64>,
}

enum CallError {
    TokenRefused,
    Api(ApiError),
}

impl KakaoClient {
    /// Creates a client for the real Kakao server.
    pub fn new(tokens: Arc<dyn TokenSource>) -> Self {
        Self::with_base_url(OFFICIAL_BASE_URL, REQUEST_TIMEOUT, tokens)
    }

    /// Creates a client for another server, so that tests need no Kakao
    /// account. Plain HTTP works only on the loopback address, because
    /// the token would otherwise travel unencrypted.
    pub fn with_base_url(
        base_url: &str,
        timeout: Duration,
        tokens: Arc<dyn TokenSource>,
    ) -> Self {
        // No connection is reused: a stale one could make it unclear
        // whether a write was sent. Redirects would repeat a request.
        let agent = ureq::Agent::config_builder()
            .https_only(!base_url.starts_with(LOOPBACK_PREFIX))
            .http_status_as_error(false)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .max_idle_connections(0)
            .timeout_global(Some(timeout))
            .build()
            .new_agent();
        Self {
            agent,
            base_url: base_url.to_owned(),
            tokens,
        }
    }

    /// Lists every task from `from` to `to`, done or not, each once.
    ///
    /// # Errors
    ///
    /// Any failed page fails the listing. A partial list would look like
    /// a complete one.
    pub fn list_tasks(
        &self,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<Task>, ApiError> {
        let mut seen_ids = HashSet::new();
        let mut tasks = Vec::new();
        for (start, end) in split_range(from, to)? {
            for task in self.list_window(start, end)? {
                if seen_ids.insert(task.task_id.clone()) {
                    tasks.push(task);
                }
            }
        }
        Ok(tasks)
    }

    /// Reads one task. Returns `None` when Kakao knows no such task.
    pub fn read_task(&self, task_id: &str) -> Result<Option<Task>, ApiError> {
        let page: TaskPage =
            self.send(Request::Get(&[("task_id", task_id)]))?;
        Ok(page.tasks.into_iter().next())
    }

    /// Marks one task as done or not done. The guards are in
    /// [`crate::service`], so other modules must not call this directly.
    pub(crate) fn set_completion(
        &self,
        task_id: &str,
        complete: bool,
    ) -> Result<(), ApiError> {
        let complete = if complete { "true" } else { "false" };
        let form = [("task_id", task_id), ("complete", complete)];
        let reply: CompleteReply = self.send(Request::Complete(&form))?;
        if reply.task_id != task_id {
            return Err(ApiError::InvalidResponse);
        }
        Ok(())
    }

    fn list_window(
        &self,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<Task>, ApiError> {
        let from = from.format("%Y%m%d").to_string();
        let to = to.format("%Y%m%d").to_string();
        let limit = PAGE_LIMIT.to_string();
        let mut tasks = Vec::new();
        for _ in 0..MAX_PAGES {
            let offset = tasks.len().to_string();
            let page: TaskPage = self.send(Request::Get(&[
                ("from", &from),
                ("to", &to),
                ("task_status", "ALL"),
                ("offset", &offset),
                ("limit", &limit),
            ]))?;
            let is_empty = page.tasks.is_empty();
            tasks.extend(page.tasks);
            if !page.has_next {
                return Ok(tasks);
            }
            if is_empty {
                break;
            }
        }
        Err(ApiError::EndlessPaging)
    }

    /// Sends a request and repeats it once with a new token after -401.
    /// The repeat is safe for a write, since Kakao refused the first one.
    fn send<T: DeserializeOwned>(
        &self,
        request: Request,
    ) -> Result<T, ApiError> {
        let token = self.tokens.access_token()?;
        match self.send_once(request, &token) {
            Err(CallError::TokenRefused) => {}
            Err(CallError::Api(error)) => return Err(error),
            Ok(reply) => return Ok(reply),
        }
        let token = self.tokens.refresh(&token)?;
        self.send_once(request, &token)
            .map_err(|error| match error {
                CallError::TokenRefused => ApiError::LoginRequired,
                CallError::Api(error) => error,
            })
    }

    fn send_once<T: DeserializeOwned>(
        &self,
        request: Request,
        token: &str,
    ) -> Result<T, CallError> {
        let bearer = format!("Bearer {token}");
        let response = match request {
            Request::Get(query) => self
                .agent
                .get(format!("{}{TASKS_PATH}", self.base_url))
                .header("Authorization", bearer)
                .query_pairs(query.iter().copied())
                .call(),
            Request::Complete(form) => self
                .agent
                .post(format!("{}{COMPLETE_PATH}", self.base_url))
                .header("Authorization", bearer)
                .send_form(form.iter().copied()),
        };
        // The causes are dropped on purpose here and below: they can
        // quote the address with the task id, or the task text.
        let unreachable = |_| CallError::Api(ApiError::Unreachable);
        let mut response = response.map_err(unreachable)?;
        let status = response.status().as_u16();
        let body = response.body_mut().read_to_vec().map_err(unreachable)?;
        if !response.status().is_success() {
            return Err(classify_failure(status, &body));
        }
        serde_json::from_slice(&body)
            .map_err(|_| CallError::Api(ApiError::InvalidResponse))
    }
}

/// Splits a range into windows Kakao accepts.
///
/// Neighbours share their border day, because the documents do not say
/// whether `to` itself is included. The caller removes duplicates.
fn split_range(
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<(NaiveDate, NaiveDate)>, ApiError> {
    if !(0..=MAX_RANGE_DAYS).contains(&(to - from).num_days()) {
        return Err(ApiError::InvalidRange);
    }
    let mut windows = Vec::new();
    let mut start = from;
    loop {
        let end = start
            .checked_add_days(Days::new(WINDOW_STEP_DAYS))
            .map_or(to, |end| end.min(to));
        windows.push((start, end));
        if end == to {
            return Ok(windows);
        }
        start = end;
    }
}

/// Maps a failed answer by its code, since Kakao may reword messages.
fn classify_failure(status: u16, body: &[u8]) -> CallError {
    let code = serde_json::from_slice::<ErrorReply>(body)
        .ok()
        .and_then(|reply| reply.code);
    let is_client_error = (400..500).contains(&status);
    CallError::Api(match code {
        Some(-401) => return CallError::TokenRefused,
        Some(-402) => ApiError::ScopeMissing,
        Some(-5) => ApiError::PermissionMissing,
        Some(-10) => ApiError::QuotaExceeded,
        Some(code) if is_client_error => ApiError::Rejected { code },
        _ => ApiError::UnexpectedStatus { status },
    })
}
