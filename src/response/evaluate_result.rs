//! Response of a `POST /evaluate` that finished.

use serde::Serialize;
use utoipa::ToSchema;

use super::EvaluationTrace;
use crate::rule::RuleValue;

/// Body of a 200 from `POST /evaluate`.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EvaluateResult {
    pub rule_set: String,
    /// One entry per rule that gave a final result (did not lead to
    /// sub-rules), in the order they ran.
    pub results: Vec<RuleResult>,
    pub trace: EvaluationTrace,
}

impl EvaluateResult {
    /// The result of the rule with this id, if it gave one.
    pub fn result(&self, rule: &str) -> Option<&RuleValue> {
        self.results
            .iter()
            .find(|r| r.rule == rule)
            .map(|r| &r.value)
    }
}

/// The final result of one rule.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct RuleResult {
    /// Rule id in the config.
    pub rule: String,
    /// Rule ids from the top-level rule down to this one.
    #[schema(example = json!(["credit_grade", "income_check"]))]
    pub path: Vec<String>,
    pub value: RuleValue,
}
