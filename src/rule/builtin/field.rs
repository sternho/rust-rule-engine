use anyhow::anyhow;
use async_trait::async_trait;
use serde::Deserialize;

use crate::rule::{Context, Rule, RuleValue};

/// Returns a field of the request (or of `data`) as the result.
///
/// ```yaml
/// type: field
/// params: { field: customer.tier, default: standard }
/// ```
///
/// Fails if the field is missing (and there is no `default`) or is not a
/// string, integer or boolean.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub field: String,
    #[serde(default)]
    pub default: Option<RuleValue>,
}

#[async_trait]
impl Rule for Field {
    async fn evaluate(&self, ctx: &mut Context) -> anyhow::Result<RuleValue> {
        match ctx.get(&self.field).filter(|v| !v.is_null()) {
            Some(v) => RuleValue::from_json(v).ok_or_else(|| {
                anyhow!(
                    "field `{}` is not a string, integer or boolean: {v}",
                    self.field
                )
            }),
            None => self
                .default
                .clone()
                .ok_or_else(|| anyhow!("field `{}` is missing", self.field)),
        }
    }
}
