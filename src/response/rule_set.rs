//! Responses of `GET /rule-sets` and `GET /rule-sets/{name}`.

use indexmap::IndexMap;
use serde::Serialize;
use utoipa::ToSchema;

use crate::config::RuleConfig;

/// Body of `GET /rule-sets`.
#[derive(Debug, Serialize, ToSchema)]
pub struct RuleSetList {
    /// Loaded rule sets, in config-file order.
    pub rule_sets: Vec<RuleSetInfo>,
}

/// Summary of a loaded rule set, for listing.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RuleSetInfo {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub timeout_ms: u64,
    /// Top-level rules, in the order they run.
    pub entry: Vec<String>,
    /// Every rule id of the set.
    pub rules: Vec<String>,
}

/// The full definition of a rule set, as returned by `GET /rule-sets/{name}`.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RuleSetDefinition {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub timeout_ms: u64,
    pub entry: Vec<String>,
    /// Rule ids in the order a breadth-first walk from `entry` reaches them,
    /// followed by any rules that cannot be reached.
    pub order: Vec<String>,
    /// Rules that no path from `entry` leads to.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unreachable: Vec<String>,
    /// Each rule as written in the config (same order): `type`, `when`,
    /// `params`, `branches`.
    pub rules: IndexMap<String, RuleConfig>,
    /// Every rule-to-sub-rule link, for drawing the tree.
    pub edges: Vec<Edge>,
}

/// `from` runs `to` as a sub-rule when its value is `branch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub branch: String,
}
