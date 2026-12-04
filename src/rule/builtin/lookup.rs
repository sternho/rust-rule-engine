use anyhow::anyhow;
use async_trait::async_trait;
use indexmap::IndexMap;
use serde::Deserialize;

use crate::rule::{Context, Rule, RuleValue};

/// Maps a field's value to a result through a table.
///
/// ```yaml
/// type: lookup
/// params:
///   field: loan_type
///   table: { personal: 100000, mortgage: 300000 }
///   default: 50000             # optional, when the value is not in the table
/// ```
///
/// The field's value (a string, integer or boolean) is looked up as text,
/// so `true` and `1` work as keys too. Fails if the field is missing or not
/// in the table and there is no `default`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lookup {
    pub field: String,
    pub table: IndexMap<String, RuleValue>,
    #[serde(default)]
    pub default: Option<RuleValue>,
}

#[async_trait]
impl Rule for Lookup {
    async fn evaluate(&self, ctx: &mut Context) -> anyhow::Result<RuleValue> {
        let key = ctx
            .get(&self.field)
            .and_then(RuleValue::from_json)
            .map(|v| v.key());
        let found = key.as_ref().and_then(|k| self.table.get(k)).cloned();
        let value = match (found, &self.default) {
            (Some(v), _) => v,
            (None, Some(d)) => {
                ctx.info(format!(
                    "{} = {} not in table, using default",
                    self.field,
                    key.as_deref().unwrap_or("missing")
                ));
                return Ok(d.clone());
            }
            (None, None) => {
                return Err(anyhow!(
                    "{} = {} is not in the table",
                    self.field,
                    key.as_deref().unwrap_or("missing")
                ))
            }
        };
        ctx.info(format!(
            "{} = {} -> {value}",
            self.field,
            key.unwrap_or_default()
        ));
        Ok(value)
    }
}
