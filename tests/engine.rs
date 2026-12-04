//! Engine behaviour: results, sub-rules, conditions, overrides and config checks.

use async_trait::async_trait;
use rule_engine::{
    ConfigError, Context, Engine, EngineConfig, EngineError, Registry, Rule, RuleValue,
    StepOutcome, StepStatus,
};
use serde::Deserialize;
use serde_json::{json, Value};

fn engine(yaml: &str) -> Engine {
    engine_with(yaml, Registry::with_builtins())
}

fn engine_with(yaml: &str, registry: Registry) -> Engine {
    Engine::new(&EngineConfig::from_yaml_str(yaml).unwrap(), &registry).unwrap()
}

fn config_error(yaml: &str) -> ConfigError {
    match Engine::new(
        &EngineConfig::from_yaml_str(yaml).unwrap(),
        &Registry::with_builtins(),
    ) {
        Ok(_) => panic!("config should be rejected"),
        Err(e) => e,
    }
}

fn samples() -> Engine {
    let cfg = EngineConfig::from_file("config/rules.yaml").unwrap();
    Engine::new(&cfg, &Registry::with_builtins()).unwrap()
}

fn applicant(score: i64, employed: bool, income: i64) -> Value {
    json!({
        "applicant": {
            "age": 30, "country": "HK", "credit_score": score,
            "employed": employed, "monthly_income": income
        },
        "loan_type": "personal"
    })
}

#[tokio::test]
async fn results_come_from_every_level() {
    let r = samples()
        .evaluate("loan_approval", applicant(700, true, 15000))
        .await
        .unwrap();
    let results: Vec<_> = r
        .results
        .iter()
        .map(|r| (r.rule.as_str(), r.path.len(), r.value.clone()))
        .collect();
    assert_eq!(
        results,
        [
            ("eligibility", 1, RuleValue::Bool(true)),
            ("require_guarantor", 3, RuleValue::Bool(true)),
            ("max_amount_b", 2, RuleValue::Int(100000)),
        ]
    );
    assert_eq!(
        r.trace.rules(),
        [
            "eligibility",
            "credit_grade",
            "income_check",
            "require_guarantor",
            "max_amount_b"
        ]
    );
    let grade = &r.trace.steps[1];
    assert_eq!(grade.value, Some(RuleValue::from("B")));
    assert_eq!(grade.outcome, Some(StepOutcome::SubRules));
    assert_eq!(grade.branch.as_deref(), Some("B"));
    assert_eq!(grade.sub_rules, ["income_check", "max_amount_b"]);
    assert_eq!(
        r.trace.steps[3].path,
        ["credit_grade", "income_check", "require_guarantor"]
    );
}

#[tokio::test]
async fn value_without_a_branch_is_a_final_result() {
    let r = samples()
        .evaluate("loan_approval", applicant(600, true, 50000))
        .await
        .unwrap();
    assert_eq!(r.result("credit_grade"), Some(&RuleValue::from("C")));
    assert_eq!(r.trace.steps.len(), 2);
}

#[tokio::test]
async fn false_condition_skips_the_rule_and_its_sub_rules() {
    let r = samples()
        .evaluate("loan_approval", applicant(700, false, 0))
        .await
        .unwrap();
    let income = r
        .trace
        .steps
        .iter()
        .find(|s| s.rule == "income_check")
        .unwrap();
    assert_eq!(income.status, StepStatus::Skipped);
    assert_eq!(income.value, None);
    assert!(income.logs[0].message.contains("skipped"));
    assert!(r.result("require_guarantor").is_none());
    assert_eq!(r.result("max_amount_b"), Some(&RuleValue::Int(100000)));
}

#[tokio::test]
async fn boolean_branch_keys() {
    let r = samples()
        .evaluate(
            "loan_approval",
            json!({"applicant": {"age": 16, "country": "HK", "credit_score": 800}}),
        )
        .await
        .unwrap();
    assert!(r.result("eligibility").is_none());
    assert_eq!(
        r.result("ineligible_reason"),
        Some(&RuleValue::from("not_eligible"))
    );
    assert_eq!(r.result("max_amount_a"), Some(&RuleValue::Int(500000)));
}

#[tokio::test]
async fn failing_rule_keeps_earlier_results_and_trace() {
    let failure = samples()
        .evaluate(
            "loan_approval",
            json!({"applicant": {"age": 20, "country": "SG"}}),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(failure.error, EngineError::RuleFailed { ref rule, .. } if rule == "credit_grade")
    );
    assert_eq!(
        failure.error.to_string(),
        "rule `credit_grade` failed: field `applicant.credit_score` is missing"
    );
    assert_eq!(failure.results.len(), 1);
    let last = failure.trace.steps.last().unwrap();
    assert_eq!(last.status, StepStatus::Failed);
    assert!(last.error.is_some());
}

#[tokio::test]
async fn unknown_rule_set() {
    let failure = samples().evaluate("nope", Value::Null).await.unwrap_err();
    assert!(matches!(failure.error, EngineError::UnknownRuleSet(_)));
    assert!(failure.trace.steps.is_empty());
}

/// Overrides all three methods of `Rule`.
#[derive(Deserialize)]
struct Parity {}

#[async_trait]
impl Rule for Parity {
    async fn when(&self, ctx: &Context) -> anyhow::Result<bool> {
        Ok(ctx.get("n").is_some())
    }

    async fn evaluate(&self, ctx: &mut Context) -> anyhow::Result<RuleValue> {
        let n = ctx.get("n").and_then(Value::as_i64).unwrap_or(0);
        ctx.set("half", n / 2);
        ctx.info(format!("n = {n}"));
        Ok(RuleValue::Int(n))
    }

    fn branch(&self, value: &RuleValue, _ctx: &Context) -> Option<String> {
        Some(
            if value.as_i64()? % 2 == 0 {
                "even"
            } else {
                "odd"
            }
            .into(),
        )
    }
}

const PARITY: &str = r#"
rule_sets:
  numbers:
    entry: [parity]
    rules:
      parity:
        type: parity
        branches:
          even: [half]
      half:
        type: field
        params: { field: half }
"#;

#[tokio::test]
async fn custom_rule_overrides_when_evaluate_and_branch() {
    let mut registry = Registry::with_builtins();
    registry.register::<Parity>("parity");
    let e = engine_with(PARITY, registry);

    // even -> sub-rule reads what the parent put in `data`
    let r = e.evaluate("numbers", json!({"n": 10})).await.unwrap();
    assert_eq!(r.results.len(), 1);
    assert_eq!(r.result("half"), Some(&RuleValue::Int(5)));
    assert_eq!(r.trace.steps[0].logs[0].message, "n = 10");

    // odd is not in branches -> the value is the result
    let r = e.evaluate("numbers", json!({"n": 7})).await.unwrap();
    assert_eq!(r.result("parity"), Some(&RuleValue::Int(7)));

    // own `when` is false -> skipped, no results
    let r = e.evaluate("numbers", json!({})).await.unwrap();
    assert!(r.results.is_empty());
    assert_eq!(r.trace.steps[0].status, StepStatus::Skipped);
}

#[tokio::test]
async fn deep_nesting_and_shared_sub_rules() {
    let e = engine(
        r#"
rule_sets:
  deep:
    entry: [a, d]
    rules:
      a: { type: constant, params: { value: 1 }, branches: { 1: [b] } }
      b: { type: constant, params: { value: go }, branches: { go: [c] } }
      c: { type: constant, params: { value: true }, branches: { true: [d] } }
      d: { type: constant, params: { value: leaf } }
"#,
    );
    let r = e.evaluate("deep", Value::Null).await.unwrap();
    let paths: Vec<_> = r.results.iter().map(|r| r.path.join(">")).collect();
    assert_eq!(paths, ["a>b>c>d", "d"]);
}

#[tokio::test]
async fn builtin_rules() {
    let e = engine(
        r#"
rule_sets:
  all:
    entry: [cmp, any, lookup, lookup_default, field, field_default, contains, missing]
    rules:
      cmp: { type: compare, params: { field: x, op: lt, value: 10, then: small, else: big } }
      any:
        type: match
        params:
          any:
            - { field: tags, op: contains, value: vip }
            - { field: x, op: gt, value: 100 }
      lookup: { type: lookup, params: { field: flag, table: { "true": yes, "false": no } } }
      lookup_default: { type: lookup, params: { field: nothing, table: {}, default: 0 } }
      field: { type: field, params: { field: user.name } }
      field_default: { type: field, params: { field: user.age, default: -1 } }
      contains: { type: compare, params: { field: user.name, op: contains, value: li } }
      missing: { type: compare, params: { field: user.age, op: missing } }
"#,
    );
    let r = e
        .evaluate(
            "all",
            json!({"x": 3, "tags": ["new", "vip"], "flag": true, "user": {"name": "alice"}}),
        )
        .await
        .unwrap();
    let values: Vec<_> = r.results.iter().map(|r| r.value.clone()).collect();
    assert_eq!(
        values,
        [
            RuleValue::from("small"),
            RuleValue::Bool(true),
            RuleValue::from("yes"),
            RuleValue::Int(0),
            RuleValue::from("alice"),
            RuleValue::Int(-1),
            RuleValue::Bool(true),
            RuleValue::Bool(true),
        ]
    );
}

#[test]
fn config_is_checked_at_load() {
    let cycle = config_error(
        r#"
rule_sets:
  s:
    entry: [a]
    rules:
      a: { type: constant, params: { value: x }, branches: { x: [b] } }
      b: { type: constant, params: { value: y }, branches: { y: [a] } }
"#,
    );
    assert_eq!(
        cycle.to_string(),
        "rule set `s`: sub-rules form a cycle: a -> b -> a"
    );

    let dangling = config_error(
        "rule_sets: { s: { entry: [a], rules: { a: { type: constant, params: { value: 1 }, branches: { 1: [zz] } } } } }",
    );
    assert!(matches!(dangling, ConfigError::DanglingSubRule { ref target, .. } if target == "zz"));

    let entry = config_error("rule_sets: { s: { entry: [zz], rules: {} } }");
    assert!(matches!(entry, ConfigError::MissingEntry { .. }));

    let kind = config_error("rule_sets: { s: { entry: [a], rules: { a: { type: nope } } } }");
    assert!(matches!(kind, ConfigError::UnknownType { .. }));

    let params = config_error(
        "rule_sets: { s: { entry: [a], rules: { a: { type: compare, params: { field: x, op: gt, value: abc } } } } }",
    );
    assert!(
        params.to_string().contains("`gt` needs a number"),
        "{params}"
    );
}

#[test]
fn bad_condition_in_when_is_rejected_when_parsing() {
    let err = EngineConfig::from_yaml_str(
        "rule_sets: { s: { entry: [a], rules: { a: { type: constant, params: { value: 1 }, when: [ { field: x, op: in, value: 3 } ] } } } }",
    )
    .unwrap_err();
    assert!(err.to_string().contains("`in` needs a list"), "{err}");
}
