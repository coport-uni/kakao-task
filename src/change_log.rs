//! Keeps the history of writes in a file, one JSON object per line.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::time::SystemTime;

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use crate::service::{Action, ChangeLog, LogEntry, LogError, WriteStage};

const LOG_FILE: &str = "changes.jsonl";

/// The change log in one folder. Several processes may share it.
pub struct FileChangeLog {
    directory: PathBuf,
}

/// `LogEntry` as it is stored, with a time a person can read.
#[derive(Serialize, Deserialize)]
struct LogLine {
    time: String,
    action: Action,
    task_id: String,
    result: WriteStage,
}

impl FileChangeLog {
    /// Creates a log in `directory`, which is made on the first write.
    pub fn new(directory: PathBuf) -> Self {
        Self { directory }
    }

    /// Opens the file and waits until no other process uses it. Closing
    /// the file releases it.
    fn open(&self) -> io::Result<File> {
        fs::create_dir_all(&self.directory)?;
        let file = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(self.directory.join(LOG_FILE))?;
        file.lock()?;
        Ok(file)
    }
}

impl ChangeLog for FileChangeLog {
    fn start(
        &self,
        entry: LogEntry,
        since: SystemTime,
        limit: usize,
    ) -> Result<bool, LogError> {
        let mut file = self.open().map_err(|_| LogError)?;
        let mut text = String::new();
        file.read_to_string(&mut text).map_err(|_| LogError)?;
        if count_started(&text, since)? >= limit {
            return Ok(false);
        }
        write_entry(&mut file, entry)?;
        Ok(true)
    }

    fn append(&self, entry: LogEntry) -> Result<(), LogError> {
        let mut file = self.open().map_err(|_| LogError)?;
        write_entry(&mut file, entry)
    }
}

/// Counts recent writes. A line that cannot be read could be one of them,
/// so it makes the whole log unusable instead of being skipped.
fn count_started(text: &str, since: SystemTime) -> Result<usize, LogError> {
    let since = DateTime::<Utc>::from(since);
    let mut count = 0;
    for line in text.lines() {
        let line: LogLine = serde_json::from_str(line).map_err(|_| LogError)?;
        let time =
            DateTime::parse_from_rfc3339(&line.time).map_err(|_| LogError)?;
        if line.result == WriteStage::Started && time >= since {
            count += 1;
        }
    }
    Ok(count)
}

fn write_entry(file: &mut File, entry: LogEntry) -> Result<(), LogError> {
    let time = DateTime::<Utc>::from(entry.time);
    let line = LogLine {
        time: time.to_rfc3339_opts(SecondsFormat::Millis, true),
        action: entry.action,
        task_id: entry.task_id,
        result: entry.stage,
    };
    let mut text = serde_json::to_string(&line).map_err(|_| LogError)?;
    text.push('\n');
    file.write_all(text.as_bytes()).map_err(|_| LogError)?;
    file.sync_all().map_err(|_| LogError)
}
