//! Everything the HTTP API sends back.
//!
//! | Type                     | Returned by                                    |
//! |--------------------------|------------------------------------------------|
//! | [`EvaluateResult`]       | `POST /evaluate` (200)                         |
//! | [`EvaluateFailure`]      | `POST /evaluate` (404, 500, 504)               |
//! | [`EvaluationTrace`]      | the `trace` in both of the above               |
//! | [`RuleSetList`]          | `GET /rule-sets`                               |
//! | [`RuleSetDefinition`]    | `GET /rule-sets/{name}`                        |
//! | [`Health`]               | `GET /health`                                  |
//! | [`ErrorBody`]            | 400s, and 404 from `GET /rule-sets/{name}`     |

mod common;
mod evaluate_failure;
mod evaluate_result;
mod rule_set;
mod trace;

pub use common::{ErrorBody, Health};
pub use evaluate_failure::EvaluateFailure;
pub use evaluate_result::{EvaluateResult, RuleResult};
pub use rule_set::{Edge, RuleSetDefinition, RuleSetInfo, RuleSetList};
pub use trace::{EvaluationTrace, LogEntry, LogLevel, StepOutcome, StepStatus, StepTrace};
