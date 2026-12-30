//! Completes and reopens tasks behind the guards G1 to G8 of the
//! development plan.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::api::KakaoClient;
use crate::error::ApiError;
use crate::task::{Task, TaskStatus};

/// G8: until phase 3 is over, only tasks with this start are written.
const TEST_PREFIX: &str = "[kakao-task test]";
/// G5: the number of writes allowed within `WRITE_WINDOW`.
const WRITE_LIMIT: usize = 10;
const WRITE_WINDOW: Duration = Duration::from_secs(60 * 60);

/// The two changes the program can make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Complete,
    Reopen,
}

/// Why a change was refused before anything was sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Kakao returned no task, or another one, for the id.
    TaskNotFound,
    /// G1: the task's text is not the text the caller expects.
    ContentMismatch,
    /// G8: the task is not a test task.
    TestTasksOnly,
    /// G2: Kakao does not allow a change.
    NotAuthorized,
    /// G3: the task repeats.
    RecurringTask,
    /// The task has a status this program does not know.
    UnknownStatus,
    /// G5: too many writes within the last hour.
    WriteLimit,
    /// The change log cannot be used, so G5 cannot be kept.
    LogUnavailable,
}

/// What became of a requested change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// G6: a read after the write showed the new state.
    Changed,
    /// G4: nothing was sent, the task already was in that state.
    AlreadyInState,
    /// Nothing was sent.
    Refused(Refusal),
    /// G7: a write was sent, but no read showed the new state. It may
    /// still take effect and must not be repeated blindly.
    Unknown,
}

/// Progress of a write in the change log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteStage {
    /// About to be sent. These entries are the ones that are counted.
    Started,
    Confirmed,
    Unconfirmed,
    Failed,
}

/// One line of the change log. It has no field for the task's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEntry {
    pub time: SystemTime,
    pub action: Action,
    pub task_id: String,
    pub stage: WriteStage,
}

/// The change log could not be read or written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogError;

/// Keeps the history of writes, which also carries the write limit
/// across program starts.
pub trait ChangeLog {
    /// Counts the `Started` entries at or after `since`.
    fn count_started(&self, since: SystemTime) -> Result<usize, LogError>;

    /// Appends one entry and returns once it is stored.
    fn append(&self, entry: LogEntry) -> Result<(), LogError>;
}

/// Changes tasks, one per call.
pub struct TaskService {
    client: KakaoClient,
    log: Arc<dyn ChangeLog>,
}

impl TaskService {
    /// Creates the service.
    pub fn new(client: KakaoClient, log: Arc<dyn ChangeLog>) -> Self {
        Self { client, log }
    }

    /// Marks a task as done, or as not done to undo a mistake.
    ///
    /// `expected_content` must equal the task's current text, which stops
    /// a wrong id from changing an unrelated task.
    ///
    /// # Errors
    ///
    /// An error means that nothing was changed: either the first read
    /// failed or Kakao rejected the write.
    pub fn change_task(
        &self,
        action: Action,
        task_id: &str,
        expected_content: &str,
    ) -> Result<Outcome, ApiError> {
        let task = self
            .client
            .read_task(task_id)?
            .filter(|task| task.task_id == task_id);
        let Some(task) = task else {
            return Ok(Outcome::Refused(Refusal::TaskNotFound));
        };
        if let Some(refusal) = find_refusal(&task, expected_content) {
            return Ok(Outcome::Refused(refusal));
        }
        if is_in_state(&task, action) {
            return Ok(Outcome::AlreadyInState);
        }
        if let Err(refusal) = self.register_write(action, task_id) {
            return Ok(Outcome::Refused(refusal));
        }

        let complete = action == Action::Complete;
        let result = match self.client.set_completion(task_id, complete) {
            Err(error) if error.is_definite_rejection() => Err(error),
            // Even a success is only believed once a read shows it.
            _ => Ok(self.confirm_write(action, task_id)),
        };
        let stage = match result {
            Ok(Outcome::Changed) => WriteStage::Confirmed,
            Ok(_) => WriteStage::Unconfirmed,
            Err(_) => WriteStage::Failed,
        };
        // A failure here must not hide what happened to the task. The
        // `Started` entry stays in the log and keeps counting.
        let _ = self.log.append(new_entry(action, task_id, stage));
        result
    }

    /// Keeps G5. The entry is stored before the write is sent, so a
    /// write can never be missing from the count.
    fn register_write(
        &self,
        action: Action,
        task_id: &str,
    ) -> Result<(), Refusal> {
        let since = SystemTime::now() - WRITE_WINDOW;
        let count = self
            .log
            .count_started(since)
            .map_err(|_| Refusal::LogUnavailable)?;
        if count >= WRITE_LIMIT {
            return Err(Refusal::WriteLimit);
        }
        self.log
            .append(new_entry(action, task_id, WriteStage::Started))
            .map_err(|_| Refusal::LogUnavailable)
    }

    fn confirm_write(&self, action: Action, task_id: &str) -> Outcome {
        match self.client.read_task(task_id) {
            Ok(Some(task))
                if task.task_id == task_id && is_in_state(&task, action) =>
            {
                Outcome::Changed
            }
            _ => Outcome::Unknown,
        }
    }
}

fn find_refusal(task: &Task, expected_content: &str) -> Option<Refusal> {
    if task.content != expected_content {
        Some(Refusal::ContentMismatch)
    } else if !task.content.starts_with(TEST_PREFIX) {
        Some(Refusal::TestTasksOnly)
    } else if !task.authorized {
        Some(Refusal::NotAuthorized)
    } else if task.is_recurring() {
        Some(Refusal::RecurringTask)
    } else if task.status == TaskStatus::Unknown {
        Some(Refusal::UnknownStatus)
    } else {
        None
    }
}

fn is_in_state(task: &Task, action: Action) -> bool {
    match (action, task.status) {
        (_, TaskStatus::Unknown) => false,
        (Action::Complete, status) => status == TaskStatus::Completed,
        (Action::Reopen, status) => status != TaskStatus::Completed,
    }
}

fn new_entry(action: Action, task_id: &str, stage: WriteStage) -> LogEntry {
    LogEntry {
        time: SystemTime::now(),
        action,
        task_id: task_id.to_owned(),
        stage,
    }
}
