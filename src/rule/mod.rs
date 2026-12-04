//! Rules: the [`Rule`] parent "class", the [`Context`] it runs with, the
//! [`RuleValue`] it returns and the [`Condition`]s used in the config. The
//! rules that ship with the engine are in [`builtin`].

mod base;
pub mod builtin;
mod condition;
pub(crate) mod context;
mod value;

pub use base::Rule;
pub use condition::{Condition, Op};
pub use context::Context;
pub use value::RuleValue;
