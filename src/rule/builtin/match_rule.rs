use async_trait::async_trait;
use serde::Deserialize;

use super::{compare::actual, no, yes};
use crate::rule::{Condition, Context, Rule, RuleValue};

/// Checks several conditions at once.
///
/// ```yaml
/// type: match
/// params:
///   all:                       # every one must hold
///     - { field: age, op: gte, value: 18 }
///     - { field: country, op: in, value: [HK, SG] }
///   any:                       # at least one must hold (if given)
///     - { field: vip, op: eq, value: true }
///     - { field: spend, op: gte, value: 10000 }
///   then: eligible             # optional, default true
///   else: not_eligible         # optional, default false
/// ```
///
/// Value: `then` when every `all` condition holds and, if `any` is given, at
/// least one `any` condition holds; otherwise `else`.
#[derive(Debug, Deserialize)]
#[serde(try_from = "Params")]
pub struct Match {
    pub all: Vec<Condition>,
    pub any: Vec<Condition>,
    pub then: RuleValue,
    pub otherwise: RuleValue,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Params {
    #[serde(default)]
    all: Vec<Condition>,
    #[serde(default)]
    any: Vec<Condition>,
    #[serde(default = "yes")]
    then: RuleValue,
    #[serde(default = "no", rename = "else")]
    otherwise: RuleValue,
}

impl TryFrom<Params> for Match {
    type Error = String;

    fn try_from(p: Params) -> Result<Self, String> {
        if p.all.is_empty() && p.any.is_empty() {
            return Err("give at least one condition in `all` or `any`".into());
        }
        Ok(Self {
            all: p.all,
            any: p.any,
            then: p.then,
            otherwise: p.otherwise,
        })
    }
}

#[async_trait]
impl Rule for Match {
    async fn evaluate(&self, ctx: &mut Context) -> anyhow::Result<RuleValue> {
        let mut holds = true;
        for c in &self.all {
            let ok = c.check(ctx)?;
            ctx.info(format!(
                "all: {c} -> {ok} (actual: {})",
                actual(ctx, &c.field)
            ));
            if !ok {
                holds = false;
                break;
            }
        }
        if holds && !self.any.is_empty() {
            holds = false;
            for c in &self.any {
                let ok = c.check(ctx)?;
                ctx.info(format!(
                    "any: {c} -> {ok} (actual: {})",
                    actual(ctx, &c.field)
                ));
                if ok {
                    holds = true;
                    break;
                }
            }
        }
        Ok(if holds {
            self.then.clone()
        } else {
            self.otherwise.clone()
        })
    }
}
