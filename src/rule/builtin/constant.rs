use async_trait::async_trait;
use serde::Deserialize;

use crate::rule::{Context, Rule, RuleValue};

/// Always gives the same value. Handy as a leaf sub-rule.
///
/// ```yaml
/// type: constant
/// params: { value: manual_review }
/// ```
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Constant {
    pub value: RuleValue,
}

#[async_trait]
impl Rule for Constant {
    async fn evaluate(&self, _ctx: &mut Context) -> anyhow::Result<RuleValue> {
        Ok(self.value.clone())
    }
}
