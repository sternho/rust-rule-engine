//! How to write your own rule, override its logic, and use it from a config.
//!
//!     cargo run --example custom_rule

use async_trait::async_trait;
use rule_engine::{Context, Engine, EngineConfig, Registry, Rule, RuleValue};
use serde::Deserialize;
use serde_json::json;

/// Scores a customer. `when` decides whether the rule applies, `evaluate`
/// works out the value, `branch` picks which `branches` entry to follow.
#[derive(Deserialize)]
struct RiskScore {
    /// Score at or above which a customer counts as risky.
    limit: i64,
}

#[async_trait]
impl Rule for RiskScore {
    /// Only new-ish accounts are scored.
    async fn when(&self, ctx: &Context) -> anyhow::Result<bool> {
        let age = ctx.get("account_age_days").and_then(|v| v.as_i64());
        Ok(age.is_none_or(|days| days < 365))
    }

    async fn evaluate(&self, ctx: &mut Context) -> anyhow::Result<RuleValue> {
        let age = ctx
            .get("account_age_days")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        if ctx.get("account_age_days").is_none() {
            ctx.warn("account_age_days missing, treating account as new");
        }
        let score = (365 - age).max(0) / 10;
        // Sub-rules can read this from `data`.
        ctx.set("risk_score", score);
        ctx.info(format!("risk score {score} (limit {})", self.limit));
        Ok(RuleValue::Int(score))
    }

    /// The value is a number, so pick the branch by comparing with `limit`.
    fn branch(&self, value: &RuleValue, _ctx: &Context) -> Option<String> {
        let score = value.as_i64()?;
        Some(if score >= self.limit { "risky" } else { "safe" }.to_string())
    }
}

const CONFIG: &str = r#"
rule_sets:
  signup:
    entry: [score]
    rules:
      score:
        type: risk_score
        params: { limit: 20 }
        branches:
          risky: [review_level]
          safe: [welcome]
      review_level:
        type: range
        params:
          field: risk_score
          bands:
            - { min: 30, value: senior_review }
            - { value: standard_review }
      welcome:
        type: constant
        params: { value: welcome_email }
"#;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut registry = Registry::with_builtins();
    registry.register::<RiskScore>("risk_score");

    let engine = Engine::new(&EngineConfig::from_yaml_str(CONFIG)?, &registry)?;
    for request in [
        json!({ "account_age_days": 10 }),
        json!({ "account_age_days": 300 }),
        json!({ "account_age_days": 900 }),
    ] {
        let result = engine.evaluate("signup", request.clone()).await?;
        println!("{request} ->\n{}\n", serde_json::to_string_pretty(&result)?);
    }
    Ok(())
}
