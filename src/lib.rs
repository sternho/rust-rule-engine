//! A config-driven rule engine.
//!
//! * [`rule`]: [`Rule`] is the "parent class" every rule implements, plus
//!   [`Context`], [`RuleValue`], [`Condition`] and the built-in rules.
//! * A rule set is a list of entry rules. Each rule gives a [`RuleValue`]
//!   (string, integer or boolean). The rule's `branches` in the config decide
//!   whether that value is a final result or leads to sub-rules, which can
//!   have sub-rules of their own, to any depth.
//! * [`request`]: what the HTTP API accepts ([`EvaluateRequest`]).
//! * [`response`]: what the HTTP API returns ([`EvaluateResult`], with a
//!   list of [`RuleResult`]s and a trace).
//! * The rule sets live in a YAML config file, see [`config::EngineConfig`].
//! * [`server`] exposes the engine as an HTTP service.

pub mod config;
pub mod engine;
pub mod request;
pub mod response;
pub mod rule;
pub mod server;
pub mod telemetry;

pub use config::EngineConfig;
pub use engine::{ConfigError, Engine, EngineError, Registry};
pub use request::EvaluateRequest;
pub use response::{
    Edge, ErrorBody, EvaluateFailure, EvaluateResult, EvaluationTrace, Health, LogEntry, LogLevel,
    RuleResult, RuleSetDefinition, RuleSetInfo, RuleSetList, StepOutcome, StepStatus, StepTrace,
};
pub use rule::{Condition, Context, Op, Rule, RuleValue};
