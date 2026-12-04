//! Maps the `type:` names used in the config file to rule constructors.

use std::{collections::HashMap, sync::Arc};

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::rule::Rule;

type Factory = dyn Fn(&Value) -> anyhow::Result<Arc<dyn Rule>> + Send + Sync;

#[derive(Default, Clone)]
pub struct Registry {
    factories: HashMap<String, Arc<Factory>>,
}

impl Registry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// A registry with the rules in [`crate::rule::builtin`] already registered.
    pub fn with_builtins() -> Self {
        let mut r = Self::new();
        crate::rule::builtin::register_builtins(&mut r);
        r
    }

    /// Registers a rule whose struct is built straight from the config's
    /// `params` by serde. This is the usual way to add a rule.
    pub fn register<T>(&mut self, kind: impl Into<String>) -> &mut Self
    where
        T: Rule + DeserializeOwned + 'static,
    {
        self.register_factory(kind, |params| {
            let rule: T = serde_json::from_value(params.clone())?;
            Ok(Arc::new(rule) as Arc<dyn Rule>)
        })
    }

    /// Registers a rule with a hand-written constructor, for rules that need
    /// more than their params (a DB pool, an HTTP client, ...).
    pub fn register_factory<F>(&mut self, kind: impl Into<String>, factory: F) -> &mut Self
    where
        F: Fn(&Value) -> anyhow::Result<Arc<dyn Rule>> + Send + Sync + 'static,
    {
        self.factories.insert(kind.into(), Arc::new(factory));
        self
    }

    pub fn contains(&self, kind: &str) -> bool {
        self.factories.contains_key(kind)
    }

    pub(crate) fn build(
        &self,
        kind: &str,
        params: &Value,
    ) -> Option<anyhow::Result<Arc<dyn Rule>>> {
        self.factories.get(kind).map(|f| f(params))
    }
}
