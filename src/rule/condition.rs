//! [`Condition`]: one check on a field, used by `when:` in the config and by
//! the `compare` and `match` rules.

use std::fmt;

use anyhow::bail;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

use super::Context;

/// A check on one field of the request (or of `data`).
///
/// ```yaml
/// { field: applicant.age, op: gte, value: 18 }
/// ```
///
/// `field` is a dotted path: `applicant.age`, `items.0.sku`. It is looked up
/// in `data` first, then in the request.
///
/// When the field is missing (or `null`), every operator except `exists` and
/// `missing` is false.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(try_from = "RawCondition")]
pub struct Condition {
    pub field: String,
    pub op: Op,
    /// What to compare with. Not used by `exists` and `missing`.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    #[schema(value_type = Object)]
    pub value: Value,
}

/// Comparison operator of a [`Condition`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    /// Equal. Numbers compare by value, so `1` equals `1.0`.
    Eq,
    /// Not equal.
    Ne,
    /// Greater than (numbers).
    Gt,
    /// Greater than or equal (numbers).
    Gte,
    /// Less than (numbers).
    Lt,
    /// Less than or equal (numbers).
    Lte,
    /// The field equals one of the values in the `value` array.
    In,
    /// The field equals none of the values in the `value` array.
    NotIn,
    /// The field is a string containing `value`, or an array with an
    /// element equal to `value`.
    Contains,
    /// The field is present and not `null`.
    Exists,
    /// The field is absent or `null`.
    Missing,
}

impl Op {
    pub fn as_str(self) -> &'static str {
        match self {
            Op::Eq => "eq",
            Op::Ne => "ne",
            Op::Gt => "gt",
            Op::Gte => "gte",
            Op::Lt => "lt",
            Op::Lte => "lte",
            Op::In => "in",
            Op::NotIn => "not_in",
            Op::Contains => "contains",
            Op::Exists => "exists",
            Op::Missing => "missing",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCondition {
    field: String,
    op: Op,
    #[serde(default)]
    value: Value,
}

impl TryFrom<RawCondition> for Condition {
    type Error = String;

    fn try_from(raw: RawCondition) -> Result<Self, String> {
        let c = Condition {
            field: raw.field,
            op: raw.op,
            value: raw.value,
        };
        c.validate()?;
        Ok(c)
    }
}

impl Condition {
    pub fn new(field: impl Into<String>, op: Op, value: impl Into<Value>) -> Result<Self, String> {
        let c = Self {
            field: field.into(),
            op,
            value: value.into(),
        };
        c.validate()?;
        Ok(c)
    }

    /// Checks that `value` suits `op`, so mistakes show up when the config
    /// is loaded rather than on a request.
    fn validate(&self) -> Result<(), String> {
        if self.field.is_empty() {
            return Err("`field` must not be empty".into());
        }
        let op = self.op.as_str();
        match self.op {
            Op::Gt | Op::Gte | Op::Lt | Op::Lte if !self.value.is_number() => {
                Err(format!("`{op}` needs a number as `value`"))
            }
            Op::In | Op::NotIn if !self.value.is_array() => {
                Err(format!("`{op}` needs a list as `value`"))
            }
            Op::Exists | Op::Missing if !self.value.is_null() => {
                Err(format!("`{op}` takes no `value`"))
            }
            Op::Eq | Op::Ne | Op::Contains if self.value.is_null() => {
                Err(format!("`{op}` needs a `value`"))
            }
            _ => Ok(()),
        }
    }

    /// Evaluates the condition against the run's request and data.
    ///
    /// Fails only when a numeric operator meets a field that is not a number.
    pub fn check(&self, ctx: &Context) -> anyhow::Result<bool> {
        let actual = ctx.get(&self.field).filter(|v| !v.is_null());
        let Some(actual) = actual else {
            return Ok(self.op == Op::Missing);
        };
        Ok(match self.op {
            Op::Exists => true,
            Op::Missing => false,
            Op::Eq => json_eq(actual, &self.value),
            Op::Ne => !json_eq(actual, &self.value),
            Op::Gt | Op::Gte | Op::Lt | Op::Lte => {
                let Some(a) = actual.as_f64() else {
                    bail!("field `{}` is not a number: {actual}", self.field);
                };
                // `validate` made sure `value` is a number.
                let b = self.value.as_f64().unwrap_or_default();
                match self.op {
                    Op::Gt => a > b,
                    Op::Gte => a >= b,
                    Op::Lt => a < b,
                    _ => a <= b,
                }
            }
            Op::In | Op::NotIn => {
                let found = self
                    .value
                    .as_array()
                    .is_some_and(|list| list.iter().any(|v| json_eq(actual, v)));
                found == (self.op == Op::In)
            }
            Op::Contains => match (actual, &self.value) {
                (Value::String(s), Value::String(part)) => s.contains(part.as_str()),
                (Value::Array(items), v) => items.iter().any(|item| json_eq(item, v)),
                _ => false,
            },
        })
    }
}

impl fmt::Display for Condition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.field, self.op.as_str())?;
        if !self.value.is_null() {
            write!(f, " {}", self.value)?;
        }
        Ok(())
    }
}

/// JSON equality where numbers compare by value (`1 == 1.0`).
pub(crate) fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}
