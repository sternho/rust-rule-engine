//! The rule definition file.
//!
//! ```yaml
//! default_timeout_ms: 30000      # optional, for rule sets with no timeout_ms
//! rule_sets:
//!   loan_approval:
//!     description: Decide a loan application   # optional
//!     timeout_ms: 5000           # optional, stop the evaluation after this long
//!     entry: [eligibility, credit_grade]       # top-level rules, run in order
//!     rules:
//!       eligibility:
//!         type: match            # name the rule was registered under
//!         when:                  # optional: skip the rule unless all hold
//!           - { field: applicant, op: exists }
//!         params:                # passed to the rule's constructor
//!           all: [ { field: applicant.age, op: gte, value: 18 } ]
//!         branches:              # value -> sub-rules to run next
//!           false: [ineligible]
//!       ineligible:
//!         type: constant
//!         params: { value: not_eligible }
//! ```

use std::path::Path;

use indexmap::IndexMap;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::rule::{Condition, RuleValue};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineConfig {
    /// Timeout for rule sets that do not set `timeout_ms`.
    #[serde(default = "default_timeout_ms")]
    pub default_timeout_ms: u64,
    pub rule_sets: IndexMap<String, RuleSetConfig>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleSetConfig {
    #[serde(default)]
    pub description: Option<String>,
    /// How long one evaluation may take before it is stopped. Defaults to
    /// the config's `default_timeout_ms`.
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    /// Top-level rules, evaluated in this order.
    pub entry: Vec<String>,
    /// Every rule of the set, top-level and sub-rules alike.
    pub rules: IndexMap<String, RuleConfig>,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RuleConfig {
    /// Registered rule type, see [`crate::Registry`].
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Conditions that must all hold for the rule to run; otherwise it is
    /// skipped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub when: Vec<Condition>,
    #[serde(default = "empty_object")]
    #[schema(value_type = Object)]
    pub params: Value,
    /// Rule value (as text: `true`, `42`, `A`) -> sub-rules to run when the
    /// rule gives that value. A value not listed here is a final result.
    #[serde(
        default,
        deserialize_with = "branch_keys",
        skip_serializing_if = "IndexMap::is_empty"
    )]
    pub branches: IndexMap<String, Vec<String>>,
}

/// Lets YAML keys be written as plain `true:`, `42:` or `A:`.
fn branch_keys<'de, D: Deserializer<'de>>(d: D) -> Result<IndexMap<String, Vec<String>>, D::Error> {
    let raw = IndexMap::<RuleValue, Vec<String>>::deserialize(d)?;
    let mut out = IndexMap::with_capacity(raw.len());
    for (value, rules) in raw {
        let key = value.key();
        if out.insert(key.clone(), rules).is_some() {
            return Err(serde::de::Error::custom(format!(
                "branch `{key}` is listed twice"
            )));
        }
    }
    Ok(out)
}

/// 30 seconds.
pub const DEFAULT_TIMEOUT_MS: u64 = 30_000;

fn default_timeout_ms() -> u64 {
    DEFAULT_TIMEOUT_MS
}

fn empty_object() -> Value {
    Value::Object(Default::default())
}

impl EngineConfig {
    pub fn from_yaml_str(s: &str) -> anyhow::Result<Self> {
        Ok(serde_yaml::from_str(s)?)
    }

    pub fn from_file(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path)
            .map_err(|e| anyhow::anyhow!("cannot read {}: {e}", path.display()))?;
        Self::from_yaml_str(&text)
    }
}
