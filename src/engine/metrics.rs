use opentelemetry::{
    global,
    metrics::{Counter, Histogram},
};

use crate::telemetry::SERVICE_NAME;

/// OpenTelemetry instruments. They do nothing unless a meter provider has
/// been installed (see [`crate::telemetry`]).
pub(super) struct Metrics {
    pub(super) evaluations: Counter<u64>,
    pub(super) evaluation_duration: Histogram<f64>,
    pub(super) rule_duration: Histogram<f64>,
}

impl Metrics {
    pub(super) fn new() -> Self {
        let meter = global::meter(SERVICE_NAME);
        Self {
            evaluations: meter
                .u64_counter("rules.evaluations")
                .with_description("Rule set evaluations, by rule set and result")
                .build(),
            evaluation_duration: meter
                .f64_histogram("rules.evaluation.duration")
                .with_description("Duration of a rule set evaluation")
                .with_unit("ms")
                .build(),
            rule_duration: meter
                .f64_histogram("rules.rule.duration")
                .with_description("Time spent in one rule's conditions and evaluate")
                .with_unit("ms")
                .build(),
        }
    }
}
