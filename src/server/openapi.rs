//! The OpenAPI document, generated from the handlers and the request and
//! response types.

use utoipa::OpenApi;

use super::handlers;
use crate::{
    config::RuleConfig,
    request::EvaluateRequest,
    response::{
        Edge, ErrorBody, EvaluateFailure, EvaluateResult, EvaluationTrace, Health, LogEntry,
        LogLevel, RuleResult, RuleSetDefinition, RuleSetInfo, RuleSetList, StepOutcome, StepStatus,
        StepTrace,
    },
    rule::{Condition, Op, RuleValue},
};

/// Where the OpenAPI document is served.
pub const OPENAPI_PATH: &str = "/api-docs/openapi.json";
/// Where Swagger UI is served.
pub const SWAGGER_UI_PATH: &str = "/swagger-ui";

#[derive(OpenApi)]
#[openapi(
    info(
        title = "rule-engine",
        description = "Evaluates config-defined rule sets. Each rule gives a string, integer \
                       or boolean; a value can be a final result or lead to sub-rules. See \
                       the README for how rules are defined."
    ),
    paths(
        handlers::health,
        handlers::list_rule_sets,
        handlers::get_rule_set,
        handlers::evaluate
    ),
    components(schemas(
        EvaluateRequest, EvaluateResult, EvaluateFailure, RuleResult, RuleValue,
        EvaluationTrace, StepTrace, StepStatus, StepOutcome, LogEntry, LogLevel, RuleSetList,
        RuleSetInfo, RuleSetDefinition, RuleConfig, Condition, Op, Edge, ErrorBody, Health,
    )),
    tags(
        (name = "rules", description = "Inspect and evaluate rule sets"),
        (name = "service", description = "Service status"),
    )
)]
pub struct ApiDoc;
