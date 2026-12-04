//! Checks the spans sent to OpenTelemetry, using an in-memory exporter
//! instead of a collector.
//!
//! Keep only tests that install the tracing subscriber in this file: `tracing`
//! caches per-callsite interest, so a test in the same binary that runs
//! without a subscriber can switch these spans off.

use std::sync::Arc;

use axum::{body::Body, http::Request};
use http_body_util::BodyExt;
use opentelemetry::{global, trace::TracerProvider as _, Value as OtelValue};
use opentelemetry_sdk::{
    propagation::TraceContextPropagator,
    trace::{InMemorySpanExporter, SdkTracerProvider, SpanData},
};
use rule_engine::{server, Engine, EngineConfig, Registry};
use serde_json::{json, Value};
use tower::ServiceExt;
use tracing_subscriber::layer::SubscriberExt as _;

const TRACE_ID: &str = "4bf92f3577b34da6a3ce929d0e0e4736";

fn engine() -> Arc<Engine> {
    let cfg = EngineConfig::from_file("config/rules.yaml").unwrap();
    Arc::new(Engine::new(&cfg, &Registry::with_builtins()).unwrap())
}

async fn post_evaluate(app: axum::Router, body: Value) -> Value {
    let req = Request::post("/evaluate")
        .header("content-type", "application/json")
        .header("traceparent", format!("00-{TRACE_ID}-00f067aa0ba902b7-01"))
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

fn attr<'a>(span: &'a SpanData, key: &str) -> Option<&'a OtelValue> {
    span.attributes
        .iter()
        .find(|kv| kv.key.as_str() == key)
        .map(|kv| &kv.value)
}

fn by_name<'a>(spans: &'a [SpanData], name: &str) -> &'a SpanData {
    spans
        .iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no span named {name}"))
}

#[tokio::test]
async fn spans_follow_the_request_and_join_the_callers_trace() {
    global::set_text_map_propagator(TraceContextPropagator::new());
    let exporter = InMemorySpanExporter::default();
    let provider = SdkTracerProvider::builder()
        .with_simple_exporter(exporter.clone())
        .build();
    let subscriber = tracing_subscriber::registry()
        .with(tracing_opentelemetry::layer().with_tracer(provider.tracer("test")));
    let _guard = tracing::subscriber::set_default(subscriber);

    let app = server::router(engine());
    let body = post_evaluate(
        app.clone(),
        json!({"rule_set": "loan_approval", "request": {
            "applicant": {"age": 30, "country": "HK", "credit_score": 800}
        }}),
    )
    .await;
    // The response points at the same trace as the caller's `traceparent`.
    assert_eq!(body["trace"]["trace_id"], TRACE_ID);

    let failed = post_evaluate(
        app,
        json!({"rule_set": "shipping_fee", "request": {"region": "mars"}}),
    )
    .await;
    assert_eq!(failed["trace"]["trace_id"], TRACE_ID);

    provider.force_flush().unwrap();
    let spans = exporter.get_finished_spans().unwrap();
    assert!(spans
        .iter()
        .all(|s| s.span_context.trace_id().to_string() == TRACE_ID));

    // First request: POST /evaluate -> rule_set -> one span per rule.
    let ok_spans: Vec<_> = spans.iter().take(5).cloned().collect();
    let http = by_name(&ok_spans, "POST /evaluate");
    let run = by_name(&ok_spans, "rule_set loan_approval");
    assert_eq!(http.parent_span_id.to_string(), "00f067aa0ba902b7");
    assert!(http.parent_span_is_remote);
    assert_eq!(run.parent_span_id, http.span_context.span_id());
    assert_eq!(
        attr(http, "http.response.status_code"),
        Some(&OtelValue::I64(200))
    );
    assert_eq!(attr(run, "rules.result"), Some(&"ok".into()));
    assert_eq!(attr(run, "rules.results"), Some(&OtelValue::I64(2)));

    for rule in ["eligibility", "credit_grade", "max_amount_a"] {
        let span = by_name(&ok_spans, &format!("rule {rule}"));
        assert_eq!(span.parent_span_id, run.span_context.span_id(), "{rule}");
    }
    let grade = by_name(&ok_spans, "rule credit_grade");
    assert_eq!(attr(grade, "rules.rule.type"), Some(&"range".into()));
    assert_eq!(attr(grade, "rules.rule.value"), Some(&"A".into()));
    assert_eq!(attr(grade, "rules.rule.outcome"), Some(&"sub_rules".into()));
    assert_eq!(attr(grade, "rules.rule.branch"), Some(&"A".into()));
    let leaf = by_name(&ok_spans, "rule max_amount_a");
    assert_eq!(
        attr(leaf, "rules.rule.path"),
        Some(&"credit_grade > max_amount_a".into())
    );
    // The rule's ctx.info(..) shows up as an event on its span.
    assert!(grade
        .events
        .iter()
        .any(|e| e.name == "applicant.credit_score = 800 -> A"));

    // Second request: the failing rule and the evaluation are marked as errors.
    let failed_spans: Vec<_> = spans.iter().skip(5).cloned().collect();
    let failed_rule = by_name(&failed_spans, "rule fee");
    assert!(matches!(
        failed_rule.status,
        opentelemetry::trace::Status::Error { .. }
    ));
    let failed_run = by_name(&failed_spans, "rule_set shipping_fee");
    assert_eq!(attr(failed_run, "rules.result"), Some(&"error".into()));
    let failed_http = by_name(&failed_spans, "POST /evaluate");
    assert_eq!(
        attr(failed_http, "http.response.status_code"),
        Some(&OtelValue::I64(500))
    );
}
