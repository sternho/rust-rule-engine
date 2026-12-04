use async_trait::async_trait;
use serde::Deserialize;
use serde_json::Value;

use super::{no, yes};
use crate::rule::{Condition, Context, Op, Rule, RuleValue};

/// Checks one condition.
///
/// ```yaml
/// type: compare
/// params: { field: applicant.age, op: gte, value: 18 }      # true / false
/// params: { field: income, op: gte, value: 20000, then: ok, else: low }
/// ```
///
/// Value: `then` when the condition holds, else `else` (default `true` and
/// `false`).
#[derive(Debug)]
pub struct Compare {
    pub condition: Condition,
    pub then: RuleValue,
    pub otherwise: RuleValue,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Params {
    field: String,
    op: Op,
    #[serde(default)]
    value: Value,
    #[serde(default = "yes")]
    then: RuleValue,
    #[serde(default = "no", rename = "else")]
    otherwise: RuleValue,
}

impl<'de> Deserialize<'de> for Compare {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let p = Params::deserialize(d)?;
        let condition = Condition::new(p.field, p.op, p.value).map_err(serde::de::Error::custom)?;
        Ok(Self {
            condition,
            then: p.then,
            otherwise: p.otherwise,
        })
    }
}

#[async_trait]
impl Rule for Compare {
    async fn evaluate(&self, ctx: &mut Context) -> anyhow::Result<RuleValue> {
        let holds = self.condition.check(ctx)?;
        ctx.info(format!(
            "{} -> {holds} (actual: {})",
            self.condition,
            actual(ctx, &self.condition.field)
        ));
        Ok(if holds {
            self.then.clone()
        } else {
            self.otherwise.clone()
        })
    }
}

/// The field's value as text for logs, or `missing`.
pub(crate) fn actual(ctx: &Context, field: &str) -> String {
    ctx.get(field)
        .map_or_else(|| "missing".to_string(), Value::to_string)
}
