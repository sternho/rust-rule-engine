//! A rule set from the config, built into a tree of rules.

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use indexmap::IndexMap;

use super::{duration_ms_u64, ConfigError, Registry};
use crate::{
    config::RuleSetConfig,
    response::{Edge, RuleSetDefinition, RuleSetInfo},
    rule::{Condition, Rule},
};

pub(super) struct Node {
    pub(super) kind: String,
    pub(super) rule: Arc<dyn Rule>,
    pub(super) when: Vec<Condition>,
    pub(super) branches: IndexMap<String, Vec<String>>,
}

pub(super) struct RuleSet {
    pub(super) entry: Vec<String>,
    pub(super) timeout: Duration,
    pub(super) nodes: BTreeMap<String, Node>,
    pub(super) config: RuleSetConfig,
}

impl RuleSet {
    pub(super) fn info(&self, name: &str) -> RuleSetInfo {
        RuleSetInfo {
            name: name.to_string(),
            description: self.config.description.clone(),
            timeout_ms: duration_ms_u64(self.timeout),
            entry: self.entry.clone(),
            rules: self.config.rules.keys().cloned().collect(),
        }
    }

    pub(super) fn definition(&self, name: &str) -> RuleSetDefinition {
        let rules = &self.config.rules;
        let edges: Vec<Edge> = rules
            .iter()
            .flat_map(|(id, rule)| {
                rule.branches.iter().flat_map(move |(branch, subs)| {
                    subs.iter().map(move |to| Edge {
                        from: id.clone(),
                        to: to.clone(),
                        branch: branch.clone(),
                    })
                })
            })
            .collect();

        let mut order: Vec<String> = Vec::new();
        for id in &self.entry {
            if !order.contains(id) {
                order.push(id.clone());
            }
        }
        let mut i = 0;
        while i < order.len() {
            let from = order[i].clone();
            for edge in edges.iter().filter(|e| e.from == from) {
                if !order.contains(&edge.to) {
                    order.push(edge.to.clone());
                }
            }
            i += 1;
        }
        let unreachable: Vec<String> = rules
            .keys()
            .filter(|id| !order.contains(id))
            .cloned()
            .collect();
        order.extend(unreachable.iter().cloned());

        RuleSetDefinition {
            name: name.to_string(),
            description: self.config.description.clone(),
            timeout_ms: duration_ms_u64(self.timeout),
            entry: self.entry.clone(),
            order,
            unreachable,
            rules: rules.clone(),
            edges,
        }
    }
}

pub(super) fn build_rule_set(
    name: &str,
    cfg: &RuleSetConfig,
    default_timeout_ms: u64,
    registry: &Registry,
) -> Result<RuleSet, ConfigError> {
    let timeout_ms = cfg.timeout_ms.unwrap_or(default_timeout_ms);
    if timeout_ms == 0 {
        return Err(ConfigError::ZeroTimeout {
            rule_set: name.into(),
        });
    }
    if cfg.entry.is_empty() {
        return Err(ConfigError::EmptyEntry {
            rule_set: name.into(),
        });
    }
    if let Some(missing) = cfg.entry.iter().find(|id| !cfg.rules.contains_key(*id)) {
        return Err(ConfigError::MissingEntry {
            rule_set: name.into(),
            rule: missing.clone(),
        });
    }

    let mut nodes = BTreeMap::new();
    for (id, rule_cfg) in &cfg.rules {
        for (branch, subs) in &rule_cfg.branches {
            if let Some(target) = subs.iter().find(|s| !cfg.rules.contains_key(*s)) {
                return Err(ConfigError::DanglingSubRule {
                    rule_set: name.into(),
                    rule: id.clone(),
                    branch: branch.clone(),
                    target: target.clone(),
                });
            }
        }

        let rule = registry
            .build(&rule_cfg.kind, &rule_cfg.params)
            .ok_or_else(|| ConfigError::UnknownType {
                rule_set: name.into(),
                rule: id.clone(),
                kind: rule_cfg.kind.clone(),
            })?
            .map_err(|source| ConfigError::BadParams {
                rule_set: name.into(),
                rule: id.clone(),
                source,
            })?;

        nodes.insert(
            id.clone(),
            Node {
                kind: rule_cfg.kind.clone(),
                rule,
                when: rule_cfg.when.clone(),
                branches: rule_cfg.branches.clone(),
            },
        );
    }

    if let Some(cycle) = find_cycle(cfg) {
        return Err(ConfigError::Cycle {
            rule_set: name.into(),
            cycle,
        });
    }

    Ok(RuleSet {
        entry: cfg.entry.clone(),
        timeout: Duration::from_millis(timeout_ms),
        nodes,
        config: cfg.clone(),
    })
}

/// A rule that is its own (indirect) sub-rule would never finish, so it is
/// rejected at load time. Returns the cycle, first rule repeated at the end.
fn find_cycle(cfg: &RuleSetConfig) -> Option<Vec<String>> {
    #[derive(Clone, Copy, PartialEq)]
    enum Mark {
        New,
        Open,
        Done,
    }

    fn visit<'a>(
        id: &'a str,
        cfg: &'a RuleSetConfig,
        marks: &mut IndexMap<&'a str, Mark>,
        stack: &mut Vec<&'a str>,
    ) -> Option<Vec<String>> {
        match marks.get(id).copied().unwrap_or(Mark::New) {
            Mark::Done => return None,
            Mark::Open => {
                let start = stack.iter().position(|s| *s == id).unwrap_or(0);
                let mut cycle: Vec<String> = stack[start..].iter().map(|s| s.to_string()).collect();
                cycle.push(id.to_string());
                return Some(cycle);
            }
            Mark::New => {}
        }
        marks.insert(id, Mark::Open);
        stack.push(id);
        for sub in cfg.rules[id].branches.values().flatten() {
            if let Some(cycle) = visit(sub, cfg, marks, stack) {
                return Some(cycle);
            }
        }
        stack.pop();
        marks.insert(id, Mark::Done);
        None
    }

    let mut marks = IndexMap::new();
    cfg.rules
        .keys()
        .find_map(|id| visit(id, cfg, &mut marks, &mut Vec::new()))
}
