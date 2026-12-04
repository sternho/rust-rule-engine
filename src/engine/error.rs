//! Errors from loading a config ([`ConfigError`]) and from an evaluation
//! ([`EngineError`]).

use thiserror::Error;

/// Problems found while turning the config into an [`Engine`](super::Engine).
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("rule set `{rule_set}`: `entry` must list at least one rule")]
    EmptyEntry { rule_set: String },
    #[error("rule set `{rule_set}`: entry rule `{rule}` is not defined")]
    MissingEntry { rule_set: String, rule: String },
    #[error("rule set `{rule_set}`, rule `{rule}`: unknown rule type `{kind}`")]
    UnknownType {
        rule_set: String,
        rule: String,
        kind: String,
    },
    #[error("rule set `{rule_set}`, rule `{rule}`: invalid params: {source}")]
    BadParams {
        rule_set: String,
        rule: String,
        #[source]
        source: anyhow::Error,
    },
    #[error(
        "rule set `{rule_set}`, rule `{rule}`: branch `{branch}` points to undefined rule `{target}`"
    )]
    DanglingSubRule {
        rule_set: String,
        rule: String,
        branch: String,
        target: String,
    },
    #[error("rule set `{rule_set}`: sub-rules form a cycle: {}", .cycle.join(" -> "))]
    Cycle {
        rule_set: String,
        cycle: Vec<String>,
    },
    #[error("rule set `{rule_set}`: timeout_ms must be at least 1")]
    ZeroTimeout { rule_set: String },
}

/// Why an evaluation stopped without finishing.
#[derive(Debug, Error)]
pub enum EngineError {
    #[error("unknown rule set `{0}`")]
    UnknownRuleSet(String),
    #[error("rule `{rule}` failed: {source:#}")]
    RuleFailed {
        rule: String,
        #[source]
        source: anyhow::Error,
    },
    #[error("rule set timed out after {timeout_ms} ms{}", while_running(.rule))]
    TimedOut {
        timeout_ms: u64,
        /// The rule that was running when time ran out.
        rule: Option<String>,
    },
    #[error("rule `{rule}` panicked: {message}")]
    RulePanicked { rule: String, message: String },
}

fn while_running(rule: &Option<String>) -> String {
    rule.as_ref()
        .map(|r| format!(" while running rule `{r}`"))
        .unwrap_or_default()
}
