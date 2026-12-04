//! [`Context`]: the state of one evaluation, handed to every rule.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde_json::{Map, Value};

use crate::response::{LogEntry, LogLevel};

/// State shared by every rule during one evaluation of a rule set.
#[derive(Debug)]
pub struct Context {
    /// Name of the rule set being evaluated.
    pub rule_set: String,
    /// The `request` object from the evaluate request. Read-only by convention.
    pub request: Value,
    /// Scratch space rules can write to, for example to hand a value to
    /// their sub-rules.
    pub data: Map<String, Value>,
    rule: String,
    started: Instant,
    deadline: Option<Instant>,
    // A Mutex so rules can log from `when(&Context)` as well as `evaluate`;
    // an Arc so the engine can still collect the logs of a rule that timed out.
    logs: Arc<Mutex<Vec<LogEntry>>>,
}

impl Context {
    pub fn new(rule_set: impl Into<String>, request: Value) -> Self {
        Self {
            rule_set: rule_set.into(),
            request,
            data: Map::new(),
            rule: String::new(),
            started: Instant::now(),
            deadline: None,
            logs: Arc::default(),
        }
    }

    /// Looks up a dotted path (`applicant.age`, `items.0.sku`). The first part
    /// is looked up in `data` first, then in the top level of `request`.
    pub fn get(&self, path: &str) -> Option<&Value> {
        let mut parts = path.split('.');
        let first = parts.next()?;
        let mut current = self.data.get(first).or_else(|| self.request.get(first))?;
        for part in parts {
            current = match current {
                Value::Object(map) => map.get(part)?,
                Value::Array(items) => items.get(part.parse::<usize>().ok()?)?,
                _ => return None,
            };
        }
        Some(current)
    }

    pub fn set(&mut self, key: impl Into<String>, value: impl Into<Value>) {
        self.data.insert(key.into(), value.into());
    }

    /// Id of the rule that is running now.
    pub fn rule(&self) -> &str {
        &self.rule
    }

    /// Time left before the rule set's timeout, or `None` if there is no
    /// timeout. Zero once the deadline has passed.
    pub fn remaining(&self) -> Option<Duration> {
        self.deadline
            .map(|d| d.saturating_duration_since(Instant::now()))
    }

    /// Returns an error once the rule set's timeout has passed.
    ///
    /// The engine stops a timed-out rule at its next `.await`. A rule that
    /// loops without awaiting cannot be stopped from outside, so call this
    /// inside such loops (`ctx.check_deadline()?;`) to give up in time.
    pub fn check_deadline(&self) -> anyhow::Result<()> {
        if self.deadline_passed() {
            anyhow::bail!("rule set timeout reached");
        }
        Ok(())
    }

    /// Records a message for the current rule. It appears in the response's
    /// `trace.steps[].logs` and is also emitted to the server log.
    ///
    /// Logging at [`LogLevel::Error`] does not stop the evaluation; return an
    /// `Err` from `when`/`evaluate` for that.
    pub fn log(&self, level: LogLevel, message: impl Into<String>) {
        let message = message.into();
        let (rule_set, rule) = (self.rule_set.as_str(), self.rule.as_str());
        match level {
            LogLevel::Debug => tracing::debug!(rule_set, rule, "{message}"),
            LogLevel::Info => tracing::info!(rule_set, rule, "{message}"),
            LogLevel::Warn => tracing::warn!(rule_set, rule, "{message}"),
            LogLevel::Error => tracing::error!(rule_set, rule, "{message}"),
        }
        let entry = LogEntry {
            level,
            message,
            at_ms: self.elapsed_ms(),
        };
        self.logs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(entry);
    }

    pub fn debug(&self, message: impl Into<String>) {
        self.log(LogLevel::Debug, message);
    }

    pub fn info(&self, message: impl Into<String>) {
        self.log(LogLevel::Info, message);
    }

    pub fn warn(&self, message: impl Into<String>) {
        self.log(LogLevel::Warn, message);
    }

    pub fn error(&self, message: impl Into<String>) {
        self.log(LogLevel::Error, message);
    }

    pub(crate) fn begin_rule(&mut self, rule: &str) {
        self.rule = rule.to_string();
    }

    pub(crate) fn take_logs(&mut self) -> Vec<LogEntry> {
        take_logs(&self.logs)
    }

    pub(crate) fn deadline_passed(&self) -> bool {
        self.remaining().is_some_and(|left| left.is_zero())
    }

    pub(crate) fn with_deadline(mut self, deadline: Instant) -> Self {
        self.deadline = Some(deadline);
        self
    }

    pub(crate) fn log_buffer(&self) -> Arc<Mutex<Vec<LogEntry>>> {
        self.logs.clone()
    }

    pub(crate) fn elapsed_ms(&self) -> f64 {
        crate::engine::millis(self.started.elapsed())
    }
}

pub(crate) fn take_logs(logs: &Mutex<Vec<LogEntry>>) -> Vec<LogEntry> {
    std::mem::take(&mut *logs.lock().unwrap_or_else(|e| e.into_inner()))
}
