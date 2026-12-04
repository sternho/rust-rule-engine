use anyhow::{anyhow, Context as _};
use async_trait::async_trait;
use serde::Deserialize;

use crate::rule::{Context, Rule, RuleValue};

/// Puts a number into a band.
///
/// ```yaml
/// type: range
/// params:
///   field: applicant.credit_score
///   bands:                       # checked in order, first match wins
///     - { min: 750, value: A }   # min is inclusive
///     - { min: 650, max: 750, value: B }   # max is exclusive
///     - { max: 650, value: C }
///   default: unknown             # optional, when no band matches
/// ```
///
/// Value: the `value` of the first band the number falls in, else `default`.
/// Fails if the field is missing or not a number, or no band matches and
/// there is no `default`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub field: String,
    pub bands: Vec<Band>,
    #[serde(default)]
    pub default: Option<RuleValue>,
}

/// One band of a [`Range`]: `min <= x < max`; either end may be left out.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Band {
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    pub value: RuleValue,
}

impl Band {
    fn contains(&self, x: f64) -> bool {
        self.min.is_none_or(|min| x >= min) && self.max.is_none_or(|max| x < max)
    }
}

#[async_trait]
impl Rule for Range {
    async fn evaluate(&self, ctx: &mut Context) -> anyhow::Result<RuleValue> {
        let x = ctx
            .get(&self.field)
            .with_context(|| format!("field `{}` is missing", self.field))?
            .as_f64()
            .ok_or_else(|| anyhow!("field `{}` is not a number", self.field))?;
        let value = self
            .bands
            .iter()
            .find(|b| b.contains(x))
            .map(|b| b.value.clone())
            .or_else(|| self.default.clone())
            .ok_or_else(|| anyhow!("{} = {x} is in no band", self.field))?;
        ctx.info(format!("{} = {x} -> {value}", self.field));
        Ok(value)
    }
}
