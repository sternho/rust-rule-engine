//! [`Engine`]: evaluates rule sets.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use indexmap::IndexMap;
use opentelemetry::{trace::TraceContextExt as _, KeyValue};
use serde_json::Value;
use thiserror::Error;
use tracing::{field::Empty, Instrument as _};
use tracing_opentelemetry::OpenTelemetrySpanExt as _;

use super::{
    duration_ms_u64,
    metrics::Metrics,
    millis,
    rule_set::{build_rule_set, Node, RuleSet},
    unix_ms, ConfigError, EngineError, Registry,
};
use crate::{
    config::EngineConfig,
    response::{
        EvaluateFailure, EvaluateResult, EvaluationTrace, RuleResult, RuleSetDefinition,
        RuleSetInfo, StepOutcome, StepStatus, StepTrace,
    },
    rule::{context::take_logs, Context, RuleValue},
};

/// Evaluates rule sets. Cheap to clone: clones share the loaded rule sets.
#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

struct Inner {
    rule_sets: IndexMap<String, RuleSet>,
    metrics: Metrics,
}

/// What the evaluation's task has done so far. Shared with
/// [`Engine::evaluate`] so an evaluation that times out or panics can still
/// report its trace and the results given so far.
#[derive(Default)]
struct Progress {
    steps: Vec<StepTrace>,
    results: Vec<RuleResult>,
    running: Option<RunningRule>,
}

struct RunningRule {
    rule: String,
    kind: String,
    path: Vec<String>,
    start_ms: f64,
    started: Instant,
}

fn lock(p: &Mutex<Progress>) -> std::sync::MutexGuard<'_, Progress> {
    p.lock().unwrap_or_else(|e| e.into_inner())
}

impl Engine {
    /// Builds every rule and checks every `entry` and `branches` target and
    /// that sub-rules form no cycle, so a bad config fails at startup, not
    /// mid-request.
    pub fn new(config: &EngineConfig, registry: &Registry) -> Result<Self, ConfigError> {
        let rule_sets = config
            .rule_sets
            .iter()
            .map(|(name, rs)| {
                let rule_set = build_rule_set(name, rs, config.default_timeout_ms, registry)?;
                Ok((name.clone(), rule_set))
            })
            .collect::<Result<_, ConfigError>>()?;
        Ok(Self {
            inner: Arc::new(Inner {
                rule_sets,
                metrics: Metrics::new(),
            }),
        })
    }

    /// The full definition of one rule set, or `None` if there is no such set.
    pub fn rule_set(&self, name: &str) -> Option<RuleSetDefinition> {
        self.inner.rule_sets.get(name).map(|rs| rs.definition(name))
    }

    pub fn rule_sets(&self) -> Vec<RuleSetInfo> {
        self.inner
            .rule_sets
            .iter()
            .map(|(name, rs)| rs.info(name))
            .collect()
    }

    /// Evaluates the rule set `name` against `request`.
    pub async fn evaluate(
        &self,
        name: &str,
        request: Value,
    ) -> Result<EvaluateResult, EvaluateFailure> {
        let span = tracing::info_span!(
            "rules.evaluate",
            otel.name = format!("rule_set {name}"),
            rules.rule_set = name,
            rules.result = Empty,
            rules.steps = Empty,
            rules.results = Empty,
            otel.status_code = Empty,
            otel.status_description = Empty,
        );
        let trace_id = Some(span.context().span().span_context().clone())
            .filter(|c| c.is_valid())
            .map(|c| c.trace_id().to_string());

        self.evaluate_inner(name, request, trace_id, &span)
            .instrument(span.clone())
            .await
    }

    async fn evaluate_inner(
        &self,
        name: &str,
        request: Value,
        trace_id: Option<String>,
        span: &tracing::Span,
    ) -> Result<EvaluateResult, EvaluateFailure> {
        let started_at_unix_ms = unix_ms();
        let started = Instant::now();
        let progress = Arc::new(Mutex::new(Progress::default()));

        let outcome = match self.inner.rule_sets.get(name) {
            Some(rs) => {
                self.run_with_timeout(name, rs.timeout, request, started, &progress)
                    .await
            }
            None => Err(EngineError::UnknownRuleSet(name.to_string())),
        };
        let (steps, results) = {
            let mut p = lock(&progress);
            (std::mem::take(&mut p.steps), std::mem::take(&mut p.results))
        };

        let trace = EvaluationTrace {
            trace_id,
            started_at_unix_ms,
            duration_ms: millis(started.elapsed()),
            steps,
        };
        let result_label = match &outcome {
            Ok(()) => "ok",
            Err(EngineError::TimedOut { .. }) => "timeout",
            Err(_) => "error",
        };
        span.record("rules.result", result_label);
        // As i64 so OpenTelemetry stores an int rather than a string.
        span.record("rules.steps", trace.steps.len() as i64);
        span.record("rules.results", results.len() as i64);
        if let Err(e) = &outcome {
            span.record("otel.status_code", "ERROR");
            span.record("otel.status_description", e.to_string());
        }
        // Unknown names are not recorded, so callers cannot grow the
        // metric's cardinality without bound.
        if !matches!(outcome, Err(EngineError::UnknownRuleSet(_))) {
            let attrs = [
                KeyValue::new("rule_set", name.to_string()),
                KeyValue::new("result", result_label),
            ];
            self.inner.metrics.evaluations.add(1, &attrs);
            self.inner
                .metrics
                .evaluation_duration
                .record(trace.duration_ms, &attrs);
        }

        tracing::info!(
            rule_set = name,
            duration_ms = trace.duration_ms,
            rules = ?trace.rules(),
            results = results.len(),
            result = result_label,
            "rule set evaluated"
        );
        match outcome {
            Ok(()) => Ok(EvaluateResult {
                rule_set: name.to_string(),
                results,
                trace,
            }),
            Err(error) => Err(EvaluateFailure {
                rule_set: name.to_string(),
                error,
                results,
                trace,
            }),
        }
    }

    /// Evaluates the rule set in its own task and stops it once `timeout`
    /// has passed. The separate task also means a rule that blocks its
    /// thread cannot hold up the reply, and a rule that panics fails only
    /// its own evaluation.
    async fn run_with_timeout(
        &self,
        name: &str,
        timeout: Duration,
        request: Value,
        started: Instant,
        progress: &Arc<Mutex<Progress>>,
    ) -> Result<(), EngineError> {
        let ctx = Context::new(name, request).with_deadline(started + timeout);
        let logs = ctx.log_buffer();

        let task = tokio::spawn({
            let engine = self.clone();
            let name = name.to_string();
            let progress = progress.clone();
            async move {
                let inner = &engine.inner;
                execute(&inner.rule_sets[&name], ctx, &progress, &inner.metrics).await
            }
            .instrument(tracing::Span::current())
        });
        let abort = task.abort_handle();

        let (error, step_error) = match tokio::time::timeout(timeout, task).await {
            Ok(Ok(result)) => return result,
            Ok(Err(join_error)) => {
                let message = panic_message(join_error);
                let rule = lock(progress).running.as_ref().map(|r| r.rule.clone());
                let err = EngineError::RulePanicked {
                    rule: rule.unwrap_or_default(),
                    message,
                };
                let text = err.to_string();
                (err, text)
            }
            Err(_elapsed) => {
                // Takes effect at the rule's next `.await`; see
                // `Context::check_deadline` for rules that never await.
                abort.abort();
                let rule = lock(progress).running.as_ref().map(|r| r.rule.clone());
                tracing::warn!(
                    rule_set = name,
                    rule = rule.as_deref(),
                    timeout_ms = duration_ms_u64(timeout),
                    "rule set timed out; cancelling it"
                );
                let err = EngineError::TimedOut {
                    timeout_ms: duration_ms_u64(timeout),
                    rule,
                };
                let text = err.to_string();
                (err, text)
            }
        };

        // Record the rule that was cut short as a failed step.
        let mut p = lock(progress);
        if let Some(running) = p.running.take() {
            let mut step = new_step(&running.rule, &running.kind, running.path, running.start_ms);
            step.duration_ms = millis(running.started.elapsed());
            step.status = StepStatus::Failed;
            step.logs = take_logs(&logs);
            step.error = Some(step_error);
            self.inner.metrics.rule_duration.record(
                step.duration_ms,
                &[
                    KeyValue::new("rule_set", name.to_string()),
                    KeyValue::new("rule", running.rule),
                    KeyValue::new("status", "failed"),
                ],
            );
            p.steps.push(step);
        }
        Err(error)
    }
}

fn panic_message(err: tokio::task::JoinError) -> String {
    match err.try_into_panic() {
        Ok(payload) => payload
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown panic".to_string()),
        Err(err) => err.to_string(),
    }
}

fn new_step(rule: &str, kind: &str, path: Vec<String>, start_ms: f64) -> StepTrace {
    StepTrace {
        rule: rule.to_string(),
        kind: kind.to_string(),
        path,
        status: StepStatus::Ok,
        start_ms,
        duration_ms: 0.0,
        value: None,
        outcome: None,
        branch: None,
        sub_rules: Vec::new(),
        logs: Vec::new(),
        error: None,
    }
}

/// Walks the rule tree depth first: each entry rule, and right after a rule
/// the sub-rules its value led to, in config order.
async fn execute(
    rs: &RuleSet,
    mut ctx: Context,
    progress: &Mutex<Progress>,
    metrics: &Metrics,
) -> Result<(), EngineError> {
    // Each item is the path from an entry rule to the rule to run.
    let mut pending: Vec<Vec<String>> = rs.entry.iter().rev().map(|id| vec![id.clone()]).collect();

    while let Some(path) = pending.pop() {
        // Lets the timeout (and other requests) in even when rules never
        // await.
        tokio::task::consume_budget().await;
        if ctx.deadline_passed() {
            return Err(EngineError::TimedOut {
                timeout_ms: duration_ms_u64(rs.timeout),
                rule: None,
            });
        }

        // Every id was checked in `build_rule_set`.
        let id = path[path.len() - 1].clone();
        let node = &rs.nodes[&id];
        ctx.begin_rule(&id);
        let start_ms = ctx.elapsed_ms();
        let rule_started = Instant::now();
        lock(progress).running = Some(RunningRule {
            rule: id.clone(),
            kind: node.kind.clone(),
            path: path.clone(),
            start_ms,
            started: rule_started,
        });

        let span = tracing::info_span!(
            "rules.rule",
            otel.name = format!("rule {id}"),
            rules.rule_set = %ctx.rule_set,
            rules.rule.id = %id,
            rules.rule.type = %node.kind,
            rules.rule.path = path.join(" > "),
            rules.rule.status = Empty,
            rules.rule.value = Empty,
            rules.rule.outcome = Empty,
            rules.rule.branch = Empty,
            otel.status_code = Empty,
            otel.status_description = Empty,
        );
        let result = evaluate_rule(node, &mut ctx).instrument(span.clone()).await;

        let mut step = new_step(&id, &node.kind, path.clone(), start_ms);
        step.duration_ms = millis(rule_started.elapsed());
        step.logs = ctx.take_logs();

        // A rule that gave up because of `ctx.check_deadline()` (or any
        // error after the deadline) counts as a timeout.
        let result = match result {
            Err(_) if ctx.deadline_passed() => Err(TimedOutInRule.into()),
            other => other,
        };
        let failure = match result {
            Err(source) => {
                let err = if source.is::<TimedOutInRule>() {
                    EngineError::TimedOut {
                        timeout_ms: duration_ms_u64(rs.timeout),
                        rule: Some(id.clone()),
                    }
                } else {
                    EngineError::RuleFailed {
                        rule: id.clone(),
                        source,
                    }
                };
                step.status = StepStatus::Failed;
                step.error = Some(err.to_string());
                Some(err)
            }
            Ok(None) => {
                step.status = StepStatus::Skipped;
                None
            }
            Ok(Some(value)) => {
                step.value = Some(value.clone());
                let branch = node
                    .rule
                    .branch(&value, &ctx)
                    .and_then(|b| node.branches.get_key_value(&b));
                match branch {
                    Some((branch, subs)) => {
                        step.outcome = Some(StepOutcome::SubRules);
                        step.branch = Some(branch.clone());
                        step.sub_rules = subs.clone();
                        for sub in subs.iter().rev() {
                            let mut sub_path = path.clone();
                            sub_path.push(sub.clone());
                            pending.push(sub_path);
                        }
                    }
                    None => {
                        step.outcome = Some(StepOutcome::Result);
                        lock(progress).results.push(RuleResult {
                            rule: id.clone(),
                            path: path.clone(),
                            value,
                        });
                    }
                }
                None
            }
        };

        span.record("rules.rule.status", step.status.as_str());
        span.record("rules.rule.value", step.value.as_ref().map(|v| v.key()));
        span.record("rules.rule.outcome", step.outcome.map(StepOutcome::as_str));
        span.record("rules.rule.branch", step.branch.as_deref());
        if let Some(error) = &step.error {
            span.record("otel.status_code", "ERROR");
            span.record("otel.status_description", error.as_str());
        }
        metrics.rule_duration.record(
            step.duration_ms,
            &[
                KeyValue::new("rule_set", ctx.rule_set.clone()),
                KeyValue::new("rule", id.clone()),
                KeyValue::new("status", step.status.as_str()),
            ],
        );
        tracing::debug!(
            parent: &span,
            duration_ms = step.duration_ms,
            status = step.status.as_str(),
            "rule finished"
        );
        {
            let mut p = lock(progress);
            p.running = None;
            p.steps.push(step);
        }

        if let Some(err) = failure {
            return Err(err);
        }
    }
    Ok(())
}

/// Checks the config's `when` conditions, then the rule's own
/// [`Rule::when`](crate::Rule::when), then evaluates it. `None` means
/// skipped.
async fn evaluate_rule(node: &Node, ctx: &mut Context) -> anyhow::Result<Option<RuleValue>> {
    for condition in &node.when {
        if !condition.check(ctx)? {
            ctx.info(format!("skipped: when `{condition}` is false"));
            return Ok(None);
        }
    }
    if !node.rule.when(ctx).await? {
        ctx.info("skipped: the rule's own `when` is false");
        return Ok(None);
    }
    let value = node.rule.evaluate(ctx).await?;
    Ok(Some(value))
}

/// Marks a rule error that happened after the deadline.
#[derive(Debug, Error)]
#[error("timed out")]
struct TimedOutInRule;
