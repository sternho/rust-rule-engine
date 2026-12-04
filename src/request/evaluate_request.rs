use serde::Deserialize;
use serde_json::Value;
use utoipa::ToSchema;

/// Body of `POST /evaluate`.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(example = json!({
    "rule_set": "loan_approval",
    "request": {
        "applicant": {
            "age": 30, "country": "HK", "credit_score": 700,
            "employed": true, "monthly_income": 15000
        },
        "loan_type": "personal"
    }
}))]
pub struct EvaluateRequest {
    /// Name of the rule set to evaluate, as defined in the config file.
    pub rule_set: String,
    /// The request object handed to the rules. Rules read it as
    /// `ctx.request`, and `field:` paths look it up. Optional; defaults to
    /// `null`.
    #[serde(default)]
    #[schema(value_type = Object)]
    pub request: Value,
}
