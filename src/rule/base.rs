use async_trait::async_trait;

use super::{Context, RuleValue};

/// The parent "class" of every rule.
///
/// Only [`evaluate`](Rule::evaluate) must be written; the other methods have
/// defaults you can override:
///
/// * [`when`](Rule::when): whether the rule applies to this request at all.
///   Runs after the `when:` conditions from the config. Default: always.
///   A rule that does not apply is reported as `skipped` and gives no result.
/// * [`evaluate`](Rule::evaluate): works out the rule's value, a string, an
///   integer or a boolean.
/// * [`branch`](Rule::branch): picks the key looked up in the rule's
///   `branches` in the config. Default: the value itself (`true`, `42`,
///   `"B"`). If the key is listed there, the sub-rules under it run next and
///   this rule's value stays in the trace only. Otherwise the value is a
///   final result, returned in the response's `results`.
///
/// A rule instance is created once when the config is loaded and shared by
/// all requests, so keep per-request state in the [`Context`], not in `self`.
#[async_trait]
pub trait Rule: Send + Sync {
    async fn when(&self, _ctx: &Context) -> anyhow::Result<bool> {
        Ok(true)
    }

    async fn evaluate(&self, ctx: &mut Context) -> anyhow::Result<RuleValue>;

    fn branch(&self, value: &RuleValue, _ctx: &Context) -> Option<String> {
        Some(value.key())
    }
}
