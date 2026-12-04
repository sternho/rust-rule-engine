//! The HTTP handlers, one per endpoint.

use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

use crate::{
    engine::{Engine, EngineError},
    request::EvaluateRequest,
    response::{
        ErrorBody, EvaluateFailure, EvaluateResult, Health, RuleSetDefinition, RuleSetList,
    },
};

/// Service health.
#[utoipa::path(
    get,
    path = "/health",
    tag = "service",
    responses((status = 200, description = "The service is up", body = Health))
)]
pub(super) async fn health() -> Json<Health> {
    Json(Health { status: "ok" })
}

/// List the loaded rule sets.
#[utoipa::path(
    get,
    path = "/rule-sets",
    tag = "rules",
    responses((status = 200, description = "Rule sets in config-file order", body = RuleSetList))
)]
pub(super) async fn list_rule_sets(State(engine): State<Arc<Engine>>) -> Json<RuleSetList> {
    Json(RuleSetList {
        rule_sets: engine.rule_sets(),
    })
}

/// Get the whole tree of one rule set.
///
/// Returns every rule as written in the config, every rule-to-sub-rule link,
/// a breadth-first order from `entry`, and any unreachable rules.
#[utoipa::path(
    get,
    path = "/rule-sets/{name}",
    tag = "rules",
    params(("name" = String, Path, description = "Rule set name", example = "loan_approval")),
    responses(
        (status = 200, description = "The rule set definition", body = RuleSetDefinition),
        (status = 404, description = "No rule set with this name", body = ErrorBody),
    )
)]
pub(super) async fn get_rule_set(
    State(engine): State<Arc<Engine>>,
    Path(name): Path<String>,
) -> Response {
    match engine.rule_set(&name) {
        Some(definition) => Json(definition).into_response(),
        None => error(StatusCode::NOT_FOUND, format!("unknown rule set `{name}`")),
    }
}

/// Evaluate a rule set.
///
/// Runs the entry rules in order and, depth first, the sub-rules their
/// values lead to. `results` lists every final result; `trace` lists every
/// rule that was looked at, its value, what it led to, how long it took and
/// the messages it logged.
#[utoipa::path(
    post,
    path = "/evaluate",
    tag = "rules",
    request_body = EvaluateRequest,
    responses(
        (status = 200, description = "The rule set was evaluated", body = EvaluateResult),
        (status = 400, description = "The request body is malformed", body = ErrorBody),
        (status = 404, description = "No rule set with this name", body = EvaluateFailure),
        (status = 500, description = "A rule failed or panicked", body = EvaluateFailure),
        (status = 504, description = "The evaluation ran longer than its `timeout_ms` \
                                       and was stopped", body = EvaluateFailure),
    )
)]
pub(super) async fn evaluate(
    State(engine): State<Arc<Engine>>,
    body: Result<Json<EvaluateRequest>, JsonRejection>,
) -> Response {
    let EvaluateRequest { rule_set, request } = match body {
        Ok(Json(body)) => body,
        Err(rejection) => {
            return error(
                StatusCode::BAD_REQUEST,
                format!("invalid evaluate request: {}", rejection.body_text()),
            )
        }
    };

    match engine.evaluate(&rule_set, request).await {
        Ok(result) => Json(result).into_response(),
        Err(failure) => {
            let status = match failure.error {
                EngineError::UnknownRuleSet(_) => StatusCode::NOT_FOUND,
                EngineError::TimedOut { .. } => StatusCode::GATEWAY_TIMEOUT,
                _ => StatusCode::INTERNAL_SERVER_ERROR,
            };
            tracing::warn!(%rule_set, error = %failure.error, "rule set evaluation failed");
            (status, Json(failure)).into_response()
        }
    }
}

fn error(status: StatusCode, message: String) -> Response {
    (status, Json(ErrorBody { error: message })).into_response()
}
