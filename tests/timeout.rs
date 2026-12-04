//! Timeouts and panics: a slow or broken rule fails only its own evaluation.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use async_trait::async_trait;
use axum::{body::Body, http::Request};
use http_body_util::BodyExt;
use rule_engine::{
    server, Context, Engine, EngineConfig, EngineError, Registry, Rule, RuleValue, StepStatus,
};
use serde::Deserialize;
use serde_json::{json, Value};
use tower::ServiceExt;

/// Logs, then sleeps (awaiting) for `ms`.
#[derive(Deserialize)]
struct Sleep {
    ms: u64,
}

#[async_trait]
impl Rule for Sleep {
    async fn evaluate(&self, ctx: &mut Context) -> anyhow::Result<RuleValue> {
        ctx.info("going to sleep");
        tokio::time::sleep(Duration::from_millis(self.ms)).await;
        Ok(true.into())
    }
}

/// Spins forever, but checks the deadline like a well-behaved rule should.
#[derive(Deserialize)]
struct Spin {}

#[async_trait]
impl Rule for Spin {
    async fn evaluate(&self, ctx: &mut Context) -> anyhow::Result<RuleValue> {
        loop {
            ctx.check_deadline()?;
            std::hint::spin_loop();
        }
    }
}

#[derive(Deserialize)]
struct Panic {}

#[async_trait]
impl Rule for Panic {
    async fn evaluate(&self, _ctx: &mut Context) -> anyhow::Result<RuleValue> {
        panic!("boom");
    }
}

const CONFIG: &str = r#"
rule_sets:
  slow:
    timeout_ms: 100
    entry: [first, sleep]
    rules:
      first: { type: constant, params: { value: done } }
      sleep: { type: sleep, params: { ms: 10000 } }
  spin:
    timeout_ms: 100
    entry: [spin]
    rules:
      spin: { type: spin }
  panic:
    entry: [panic]
    rules:
      panic: { type: panic }
"#;

fn engine() -> Engine {
    let mut registry = Registry::with_builtins();
    registry
        .register::<Sleep>("sleep")
        .register::<Spin>("spin")
        .register::<Panic>("panic");
    Engine::new(&EngineConfig::from_yaml_str(CONFIG).unwrap(), &registry).unwrap()
}

#[tokio::test]
async fn awaiting_rule_is_cancelled() {
    let started = Instant::now();
    let failure = engine().evaluate("slow", Value::Null).await.unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(matches!(
        failure.error,
        EngineError::TimedOut { timeout_ms: 100, rule: Some(ref r) } if r == "sleep"
    ));
    assert_eq!(
        failure.error.to_string(),
        "rule set timed out after 100 ms while running rule `sleep`"
    );
    // The result given before the timeout is kept.
    assert_eq!(failure.results.len(), 1);
    let cut = failure.trace.steps.last().unwrap();
    assert_eq!(cut.rule, "sleep");
    assert_eq!(cut.status, StepStatus::Failed);
    assert_eq!(cut.logs[0].message, "going to sleep");
}

#[tokio::test]
async fn rule_that_checks_the_deadline_stops_itself() {
    let failure = engine().evaluate("spin", Value::Null).await.unwrap_err();
    assert!(matches!(
        failure.error,
        EngineError::TimedOut { rule: Some(_), .. }
    ));
    assert_eq!(failure.trace.steps[0].status, StepStatus::Failed);
}

#[tokio::test]
async fn panic_fails_only_its_evaluation() {
    let e = engine();
    let failure = e.evaluate("panic", Value::Null).await.unwrap_err();
    assert_eq!(failure.error.to_string(), "rule `panic` panicked: boom");
    assert_eq!(failure.trace.steps[0].status, StepStatus::Failed);
    // The engine still works.
    assert!(e.evaluate("slow", Value::Null).await.is_err());
}

#[tokio::test]
async fn http_status_codes() {
    let app = server::router(Arc::new(engine()));
    for (rule_set, expected) in [("slow", 504), ("panic", 500)] {
        let req = Request::post("/evaluate")
            .header("content-type", "application/json")
            .body(Body::from(json!({"rule_set": rule_set}).to_string()))
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status().as_u16(), expected, "{rule_set}");
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert!(body["trace"]["steps"].is_array());
    }
}
