//! [`RuleValue`]: what a rule evaluates to.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

/// The value a rule evaluates to: a string, an integer or a boolean.
///
/// In JSON and YAML it is written as the plain value (`"A"`, `42`, `true`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(untagged, expecting = "a string, an integer or a boolean")]
pub enum RuleValue {
    Bool(bool),
    Int(i64),
    String(String),
}

impl RuleValue {
    /// The text used to look this value up in a rule's `branches`:
    /// `"true"`, `"42"` or the string itself.
    pub fn key(&self) -> String {
        self.to_string()
    }

    /// Converts a JSON value. Only strings, booleans and whole numbers that
    /// fit in an `i64` convert; anything else gives `None`.
    pub fn from_json(value: &Value) -> Option<Self> {
        match value {
            Value::Bool(b) => Some(Self::Bool(*b)),
            Value::String(s) => Some(Self::String(s.clone())),
            Value::Number(n) => n.as_i64().map(Self::Int),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(i) => Some(*i),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s),
            _ => None,
        }
    }
}

impl fmt::Display for RuleValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(b) => write!(f, "{b}"),
            Self::Int(i) => write!(f, "{i}"),
            Self::String(s) => f.write_str(s),
        }
    }
}

impl From<bool> for RuleValue {
    fn from(b: bool) -> Self {
        Self::Bool(b)
    }
}

impl From<i64> for RuleValue {
    fn from(i: i64) -> Self {
        Self::Int(i)
    }
}

impl From<i32> for RuleValue {
    fn from(i: i32) -> Self {
        Self::Int(i.into())
    }
}

impl From<&str> for RuleValue {
    fn from(s: &str) -> Self {
        Self::String(s.to_string())
    }
}

impl From<String> for RuleValue {
    fn from(s: String) -> Self {
        Self::String(s)
    }
}

impl From<RuleValue> for Value {
    fn from(v: RuleValue) -> Self {
        match v {
            RuleValue::Bool(b) => Value::Bool(b),
            RuleValue::Int(i) => Value::from(i),
            RuleValue::String(s) => Value::String(s),
        }
    }
}
