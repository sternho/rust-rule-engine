//! The HTTP API.

use std::sync::Arc;

use axum::{body::Body, http::Request};
use http_body_util::BodyExt;
use rule_engine::{server, Engine, EngineConfig, Registry};
use serde_json::{json, Value};
use tower::ServiceExt;

fn app() -> axum::Router {
    let cfg = EngineConfig::from_file("config/rules.yaml").unwrap();
    server::router(Arc::new(
        Engine::new(&cfg, &Registry::with_builtins()).unwrap(),
    ))
}

async fn call(req: Request<Body>) -> (u16, Value) {
    let res = app().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

fn post(uri: &str, body: Value) -> Request<Body> {
    Request::post(uri)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn get(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).unwrap()
}

#[tokio::test]
async fn evaluate_returns_results_and_trace() {
    let (status, body) = call(post(
        "/evaluate",
        json!({"rule_set": "loan_approval", "request": {
            "applicant": {"age": 30, "country": "HK", "credit_score": 800}
        }}),
    ))
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["rule_set"], "loan_approval");
    assert_eq!(
        body["results"],
        json!([
            {"rule": "eligibility", "path": ["eligibility"], "value": true},
            {"rule": "max_amount_a", "path": ["credit_grade", "max_amount_a"], "value": 500000}
        ])
    );
    assert!(body["trace"]["duration_ms"].is_number());
    assert!(body["trace"]["started_at_unix_ms"].is_u64());

    let step = &body["trace"]["steps"][1];
    assert_eq!(step["rule"], "credit_grade");
    assert_eq!(step["type"], "range");
    assert_eq!(step["status"], "ok");
    assert_eq!(step["value"], "A");
    assert_eq!(step["outcome"], "sub_rules");
    assert_eq!(step["branch"], "A");
    assert_eq!(step["sub_rules"], json!(["max_amount_a"]));
    assert_eq!(step["logs"][0]["level"], "info");
    assert!(step["start_ms"].is_number());
    // Empty / absent fields are left out.
    let leaf = &body["trace"]["steps"][2];
    assert_eq!(leaf["outcome"], "result");
    assert!(leaf.get("logs").is_none());
    assert!(leaf.get("branch").is_none());
    assert!(leaf.get("error").is_none());
}

#[tokio::test]
async fn request_is_optional() {
    let (status, body) = call(post("/evaluate", json!({"rule_set": "shipping_fee"}))).await;
    assert_eq!(status, 500);
    assert_eq!(
        body["error"],
        "rule `fee` failed: region = missing is not in the table"
    );
    assert_eq!(body["trace"]["steps"][0]["status"], "failed");
    assert_eq!(body["results"], json!([]));
}

#[tokio::test]
async fn errors() {
    let (status, body) = call(post("/evaluate", json!({"rule_set": "nope"}))).await;
    assert_eq!(status, 404);
    assert_eq!(body["error"], "unknown rule set `nope`");

    let (status, body) = call(post("/evaluate", json!({"request": {}}))).await;
    assert_eq!(status, 400);
    assert!(body["error"].as_str().unwrap().contains("rule_set"));

    let (status, _) = call(post("/evaluate", json!({"rule_set": "x", "extra": 1}))).await;
    assert_eq!(status, 400);

    let (status, _) = call(get("/rule-sets/nope")).await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn list_and_definition() {
    let (status, body) = call(get("/rule-sets")).await;
    assert_eq!(status, 200);
    assert_eq!(body["rule_sets"][0]["name"], "loan_approval");
    assert_eq!(
        body["rule_sets"][0]["entry"],
        json!(["eligibility", "credit_grade"])
    );
    assert_eq!(body["rule_sets"][1]["timeout_ms"], 30000);

    let (status, body) = call(get("/rule-sets/loan_approval")).await;
    assert_eq!(status, 200);
    assert_eq!(body["timeout_ms"], 5000);
    assert_eq!(
        body["order"],
        json!([
            "eligibility",
            "credit_grade",
            "ineligible_reason",
            "max_amount_a",
            "income_check",
            "max_amount_b",
            "require_guarantor"
        ])
    );
    assert!(body.get("unreachable").is_none());
    assert_eq!(
        body["edges"][0],
        json!({"from": "eligibility", "to": "ineligible_reason", "branch": "false"})
    );
    assert_eq!(body["rules"]["income_check"]["when"][0]["op"], "eq");
    assert_eq!(
        body["rules"]["credit_grade"]["branches"]["B"],
        json!(["income_check", "max_amount_b"])
    );
}

#[tokio::test]
async fn health_and_openapi() {
    let (status, body) = call(get("/health")).await;
    assert_eq!((status, body), (200, json!({"status": "ok"})));

    let (status, doc) = call(get("/api-docs/openapi.json")).await;
    assert_eq!(status, 200);
    assert!(doc["paths"]["/evaluate"]["post"].is_object());
    assert!(doc["components"]["schemas"]["RuleValue"].is_object());
}
