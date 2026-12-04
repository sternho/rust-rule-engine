//! Response of a `POST /evaluate` that stopped with an error.

use serde::Serialize;
use thiserror::Error;
use utoipa::ToSchema;

use super::{EvaluationTrace, RuleResult};
use crate::engine::EngineError;

/// Body of a 404, 500 or 504 from `POST /evaluate`: what went wrong, the
/// results given before that, and the trace up to that point.
#[derive(Debug, Serialize, Error, ToSchema)]
#[error("{error}")]
pub struct EvaluateFailure {
    pub rule_set: String,
    /// What went wrong.
    #[serde(serialize_with = "as_string")]
    #[schema(value_type = String, example = "rule `credit_grade` failed: field `applicant.credit_score` is missing")]
    #[source]
    pub error: EngineError,
    /// Results of the rules that finished before the failure.
    pub results: Vec<RuleResult>,
    pub trace: EvaluationTrace,
}

fn as_string<S: serde::Serializer>(e: &EngineError, s: S) -> Result<S::Ok, S::Error> {
    s.collect_str(e)
}
