//! The rules that ship with the engine, one per file. They double as
//! examples of how to implement [`Rule`](super::Rule).
//!
//! | `type:` in the config | Rule           | Value                                  |
//! |-----------------------|----------------|----------------------------------------|
//! | `compare`             | [`Compare`]    | `then` / `else` (default `true`/`false`) |
//! | `match`               | [`Match`]      | `then` / `else` over `all` / `any` conditions |
//! | `range`               | [`Range`]      | the `value` of the band a number falls in |
//! | `lookup`              | [`Lookup`]     | the table entry for a field's value     |
//! | `field`               | [`Field`]      | a field of the request, as is           |
//! | `constant`            | [`Constant`]   | a fixed value                           |

mod compare;
mod constant;
mod field;
mod lookup;
mod match_rule;
mod range;

pub use compare::Compare;
pub use constant::Constant;
pub use field::Field;
pub use lookup::Lookup;
pub use match_rule::Match;
pub use range::{Band, Range};

use crate::Registry;

/// Registers every built-in rule under its config `type:` name.
pub fn register_builtins(registry: &mut Registry) {
    registry
        .register::<Compare>("compare")
        .register::<Match>("match")
        .register::<Range>("range")
        .register::<Lookup>("lookup")
        .register::<Field>("field")
        .register::<Constant>("constant");
}

pub(crate) fn yes() -> crate::RuleValue {
    crate::RuleValue::Bool(true)
}

pub(crate) fn no() -> crate::RuleValue {
    crate::RuleValue::Bool(false)
}
