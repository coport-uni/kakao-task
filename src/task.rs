//! Task data as Kakao returns it.
//!
//! No type here implements `Debug`, because task text names real people
//! and must not reach a log by accident.

use serde::Deserialize;

/// State of a task. A value Kakao adds later becomes `Unknown`, so that
/// it is refused instead of being taken for an open task.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "UPPERCASE")]
pub enum TaskStatus {
    Scheduled,
    Delayed,
    Completed,
    #[serde(other)]
    Unknown,
}

/// Due date details of a task.
#[derive(Clone, Deserialize)]
pub struct DueInfo {
    /// Due date as `yyyyMMdd`.
    pub due_date: String,
    /// Alarm time as `HHmm`.
    pub alarm_time: Option<String>,
    /// Kept unparsed: any value at all marks the task as recurring.
    pub recur: Option<serde_json::Value>,
}

/// One Talk Calendar task.
#[derive(Clone, Deserialize)]
pub struct Task {
    pub task_id: String,
    pub content: String,
    pub status: TaskStatus,
    /// Whether Kakao allows a change. A missing value counts as no.
    #[serde(default)]
    pub authorized: bool,
    pub due_info: Option<DueInfo>,
}

impl Task {
    /// Tells whether the task repeats, because completing one repetition
    /// has effects that are not documented.
    pub fn is_recurring(&self) -> bool {
        self.due_info
            .as_ref()
            .is_some_and(|due_info| due_info.recur.is_some())
    }
}
