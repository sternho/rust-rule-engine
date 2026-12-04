//! The `trace` part of a `POST /evaluate` response.

use serde::Serialize;
use utoipa::ToSchema;

use crate::rule::RuleValue;

/// Timing and per-rule details of one evaluation.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EvaluationTrace {
    /// OpenTelemetry trace id of this evaluation, for finding it in your
    /// tracing backend. Present only when trace export is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    /// Wall-clock start, in milliseconds since the Unix epoch.
    pub started_at_unix_ms: u64,
    pub duration_ms: f64,
    /// Every rule that was looked at, in the order it ran (depth first:
    /// a rule's sub-rules come right after it).
    pub steps: Vec<StepTrace>,
}

impl EvaluationTrace {
    /// Ids of the rules that were looked at, in order.
    pub fn rules(&self) -> Vec<&str> {
        self.steps.iter().map(|s| s.rule.as_str()).collect()
    }
}

/// What happened in one rule.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StepTrace {
    /// Rule id in the config.
    pub rule: String,
    /// Rule type (`type:` in the config).
    #[serde(rename = "type")]
    pub kind: String,
    /// Rule ids from the top-level rule down to this one. Its length minus
    /// one is the depth.
    #[schema(example = json!(["credit_grade", "income_check"]))]
    pub path: Vec<String>,
    pub status: StepStatus,
    /// Milliseconds from the start of the evaluation to the start of this rule.
    pub start_ms: f64,
    /// Time spent in this rule's conditions and `evaluate`, in milliseconds.
    pub duration_ms: f64,
    /// The value the rule gave; absent if it was skipped or failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<RuleValue>,
    /// `result` (the value is a final result) or `sub_rules` (the value led
    /// to sub-rules); absent if the rule was skipped or failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<StepOutcome>,
    /// The `branches` key that matched, when the outcome is `sub_rules`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The sub-rules that run next, when the outcome is `sub_rules`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sub_rules: Vec<String>,
    /// Messages the rule wrote with `ctx.info(..)`, `ctx.error(..)`, ...,
    /// and why it was skipped.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub logs: Vec<LogEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Ok,
    /// A `when` condition was false, so the rule did not run.
    Skipped,
    Failed,
}

impl StepStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            StepStatus::Ok => "ok",
            StepStatus::Skipped => "skipped",
            StepStatus::Failed => "failed",
        }
    }
}

/// What a rule's value led to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum StepOutcome {
    /// The value is a final result, listed in the response's `results`.
    Result,
    /// The value matched a `branches` key and its sub-rules ran next.
    SubRules,
}

impl StepOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            StepOutcome::Result => "result",
            StepOutcome::SubRules => "sub_rules",
        }
    }
}

/// A message a rule wrote with [`Context::log`](crate::Context::log) (or
/// `info`, `warn`, ...). It is returned in the response under that rule's step.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LogEntry {
    pub level: LogLevel,
    pub message: String,
    /// Milliseconds since the evaluation started.
    pub at_ms: f64,
}

/// Severity of a [`LogEntry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}
