# rust-rule-engine

A rule engine written in Rust and run as a web service. Rules are grouped
into **rule sets** defined in a YAML config file. Each rule gives a value
(a string, an integer or a boolean). That value is either a **final result**,
or it leads to **sub-rules**, which can have sub-rules of their own, to any
depth.

It uses the same framework and layout as
[workflow-engine](https://github.com/sternho/workflow-engine): axum, utoipa
(OpenAPI + Swagger UI), OpenTelemetry, a `Registry` of rule types, and a trait
whose methods you override.

## What it is for

You write rules as Rust types that implement `Rule` (or use the built-in
ones), and arrange them into rule sets in a config file. A client evaluates
a rule set with one HTTP call and gets back a list of results and a trace of
what happened.

- **Two kinds of output:** a rule's value is a final result, or, through the
  config's `branches`, it leads to more rules.
- **Nested sub-rules:** sub-rules can branch again, to any depth.
- **Conditions:** `when:` in the config, or `Rule::when` in code, skips a rule
  that does not apply.
- **Override what you need:** `when`, `evaluate` and `branch` on the `Rule` trait.
- **List of results:** one entry per rule that gave a final result, with
  the path of rules that led to it.
- **Trace in every response:** every rule that was looked at, its value, what
  it led to, how long it took and the messages it logged.
- **Safety:** a timeout per rule set, and sub-rule cycles are rejected at startup.
- **Observable:** OpenTelemetry traces and metrics over OTLP, Swagger UI.

## Quick start

Needs Rust 1.89 or newer ([rustup](https://rustup.rs)).

```sh
git clone https://github.com/sternho/rust-rule-engine
cd rust-rule-engine
cargo run            # loads config/rules.yaml, listens on http://localhost:8080
```

Then, in another terminal:

```sh
# List the rule sets
curl localhost:8080/rule-sets

# Evaluate one
curl -XPOST localhost:8080/evaluate -H 'content-type: application/json' -d '{
  "rule_set": "loan_approval",
  "request": {
    "applicant": { "age": 30, "country": "HK", "credit_score": 700,
                   "employed": true, "monthly_income": 15000 },
    "loan_type": "mortgage"
  }
}'
```

Or open <http://localhost:8080/swagger-ui> to try the API in the browser.

`config/rules.yaml` holds two **sample** rule sets, `loan_approval` and
`shipping_fee`, built only from the built-in rules. Replace them with your
own. Some tests read the samples, so move them rather than delete them if you
keep the tests.

### Repository layout

| Path                     | What                                                    |
|--------------------------|---------------------------------------------------------|
| `src/main.rs`            | Reads settings, registers rules, starts the server      |
| `src/lib.rs`             | Library root: declares the modules, re-exports the main types |
| `src/rule/`              | `Rule` (`base.rs`), `Context`, `RuleValue`, `Condition` |
| `src/rule/builtin/`      | Built-in rules, one file each (`compare.rs`, `range.rs`, ...) |
| `src/request/`           | Request bodies the API accepts (`EvaluateRequest`)      |
| `src/response/`          | Response bodies the API returns (`EvaluateResult`, `EvaluateFailure`, trace, ...) |
| `src/config/`            | The YAML config format                                  |
| `src/engine/`            | `Engine` (`runner.rs`), building rule sets from the config, `Registry`, errors, metrics |
| `src/server/`            | HTTP handlers, OpenAPI document, CORS, request tracing  |
| `src/telemetry/`         | Logging and OpenTelemetry setup                         |
| `config/rules.yaml`      | Sample rule sets                                        |
| `examples/custom_rule.rs`| A custom rule, run with `cargo run --example custom_rule` |
| `tests/`                 | Engine, HTTP, timeout and telemetry tests               |

## Concepts

### Rule sets, rules and sub-rules

```yaml
rule_sets:
  loan_approval:
    timeout_ms: 5000
    entry: [eligibility, credit_grade]      # top-level rules, run in order
    rules:
      credit_grade:
        type: range                         # registered rule type
        params:                             # constructor params
          field: applicant.credit_score
          bands:
            - { min: 750, value: A }
            - { min: 650, max: 750, value: B }
            - { max: 650, value: C }
        branches:                           # value -> sub-rules
          A: [max_amount_a]
          B: [income_check, max_amount_b]
          # C is not listed, so C is a final result
      income_check:
        type: compare
        when:                               # skip unless every condition holds
          - { field: applicant.employed, op: eq, value: true }
        params: { field: applicant.monthly_income, op: gte, value: 20000,
                  then: income_ok, else: income_low }
        branches:
          income_low: [require_guarantor]   # one level deeper
      # ...
```

How a rule set is evaluated:

1. The `entry` rules run in order.
2. For each rule, the `when` conditions are checked first. If one is false
   the rule is **skipped**: it gives no value and none of its sub-rules run.
3. The rule is evaluated and gives a value.
4. If the value (as text: `true`, `42`, `B`) is a key in `branches`, the
   sub-rules listed under it run next, right after this rule (depth first),
   and the value stays in the trace only. Otherwise the value is a **final
   result** and is added to `results`.

The same rule can be listed under several branches. A rule that would
end up being its own sub-rule is rejected at
startup (`sub-rules form a cycle: a -> b -> a`), as are unknown rule types,
bad params, and `entry` or `branches` targets that do not exist.

YAML branch keys can be written plainly: `true:`, `false:`, `1:`, `A:`.

### `Rule`: the parent "class"

```rust
#[async_trait]
pub trait Rule: Send + Sync {
    /// Does the rule apply? Runs after the config's `when`. Default: yes.
    async fn when(&self, ctx: &Context) -> anyhow::Result<bool> { Ok(true) }
    /// Works out the value. Required.
    async fn evaluate(&self, ctx: &mut Context) -> anyhow::Result<RuleValue>;
    /// Which `branches` key to follow. Default: the value itself.
    fn branch(&self, value: &RuleValue, ctx: &Context) -> Option<String> { Some(value.key()) }
}
```

`RuleValue` is `Bool(bool)`, `Int(i64)` or `String(String)`, written in JSON
as the plain value.

`Context` holds the `request` object, a `data` map that rules can write to
(for example to hand a value to their sub-rules), `ctx.get("a.b.0")` to read a
dotted path (from `data` first, then `request`), and the logging methods.
Rules are built once at startup and shared by all requests, so per-request
state belongs in `Context`.

### Writing your own rule

```rust
#[derive(Deserialize)]           // fields come from `params` in the config
struct RiskScore { limit: i64 }

#[async_trait]
impl Rule for RiskScore {
    async fn evaluate(&self, ctx: &mut Context) -> anyhow::Result<RuleValue> {
        let score = 42;
        ctx.set("risk_score", score);          // sub-rules can read it
        ctx.info(format!("score {score}"));
        Ok(RuleValue::Int(score))
    }
    // Override to branch on something other than the exact value.
    fn branch(&self, value: &RuleValue, _ctx: &Context) -> Option<String> {
        Some(if value.as_i64()? >= self.limit { "risky" } else { "safe" }.into())
    }
}

registry.register::<RiskScore>("risk_score");
```

Register it in `src/main.rs`. If a rule needs more than its params, such as a
DB pool or an HTTP client, use `registry.register_factory(...)`. To see a
working example, run `cargo run --example custom_rule`.

### Built-in rules

| type       | params                                              | value                                         |
|------------|-----------------------------------------------------|-----------------------------------------------|
| `compare`  | `field`, `op`, `value`, `then?`, `else?`            | `then` if the condition holds, else `else` (default `true` / `false`) |
| `match`    | `all?: [cond]`, `any?: [cond]`, `then?`, `else?`    | `then` if every `all` holds and (if given) one `any` holds |
| `range`    | `field`, `bands: [{min?, max?, value}]`, `default?` | `value` of the first band with `min <= x < max` |
| `lookup`   | `field`, `table: {key: value}`, `default?`          | the table entry for the field's value         |
| `field`    | `field`, `default?`                                 | the field itself (string, integer or boolean) |
| `constant` | `value`                                             | `value`                                       |

### Conditions

Used by `when:`, `compare` and `match`:

```yaml
{ field: applicant.age, op: gte, value: 18 }
```

| op                      | true when                                                |
|-------------------------|----------------------------------------------------------|
| `eq`, `ne`              | equal / not equal (`1` equals `1.0`)                     |
| `gt`, `gte`, `lt`, `lte`| number comparison; a field that is not a number is an error |
| `in`, `not_in`          | the field is / is not one of the `value` list            |
| `contains`              | a string contains `value`, or an array has an element equal to it |
| `exists`, `missing`     | the field is present and not `null` / absent or `null`   |

A missing field makes every operator false except `exists` and `missing`.
A `value` that does not suit the operator (`gt` with a string, `in` without a
list) is rejected when the config is loaded.

## API

```sh
cargo run                                   # reads config/rules.yaml, listens on 0.0.0.0:8080
RULES_CONFIG=my.yaml BIND_ADDR=127.0.0.1:3000 RUST_LOG=debug cargo run
```

| Variable             | Default             | Meaning                                         |
|----------------------|---------------------|-------------------------------------------------|
| `RULES_CONFIG`       | `config/rules.yaml` | Rule config file                                |
| `BIND_ADDR`          | `0.0.0.0:8080`      | Address to listen on                            |
| `RUST_LOG`           | `info`              | Log level                                       |
| `CORS_ALLOW_ORIGINS` | (none)              | Comma-separated origins allowed to call the API from a browser, or `*` |

| Method | Path                     | Body                                          |
|--------|--------------------------|-----------------------------------------------|
| GET    | `/health`                |                                               |
| GET    | `/rule-sets`             |                                               |
| GET    | `/rule-sets/{name}`      | (returns the whole tree of one rule set)      |
| POST   | `/evaluate`              | `{ "rule_set": "<name>", "request": {..} }`   |
| GET    | `/swagger-ui`            | Swagger UI                                    |
| GET    | `/api-docs/openapi.json` | OpenAPI 3.1 document                          |

### `POST /evaluate`

| Field      | Required | Meaning                                                   |
|------------|----------|-----------------------------------------------------------|
| `rule_set` | yes      | Name of the rule set, as defined in the config file       |
| `request`  | no       | Any JSON (default `null`). Rules read it as `ctx.request`; `field:` paths look it up |

A body with no `rule_set`, a field of the wrong type, an unknown field, or
one that is not JSON returns 400.

The request from [Quick start](#quick-start) returns:

```json
{
  "rule_set": "loan_approval",
  "results": [
    { "rule": "eligibility", "path": ["eligibility"], "value": true },
    { "rule": "require_guarantor",
      "path": ["credit_grade", "income_check", "require_guarantor"], "value": true },
    { "rule": "max_amount_b", "path": ["credit_grade", "max_amount_b"], "value": 300000 }
  ],
  "trace": {
    "started_at_unix_ms": 1796343078620,
    "duration_ms": 0.759,
    "steps": [
      { "rule": "eligibility", "type": "match", "path": ["eligibility"], "status": "ok",
        "start_ms": 0.197, "duration_ms": 0.188, "value": true, "outcome": "result",
        "logs": [ { "level": "info", "message": "all: applicant.age gte 18 -> true (actual: 30)", "at_ms": 0.345 } ] },
      { "rule": "credit_grade", "type": "range", "path": ["credit_grade"], "status": "ok",
        "start_ms": 0.432, "duration_ms": 0.035, "value": "B",
        "outcome": "sub_rules", "branch": "B", "sub_rules": ["income_check", "max_amount_b"],
        "logs": [ { "level": "info", "message": "applicant.credit_score = 700 -> B", "at_ms": 0.466 } ] },
      { "rule": "income_check", "type": "compare", "path": ["credit_grade", "income_check"],
        "status": "ok", "start_ms": 0.484, "duration_ms": 0.043, "value": "income_low",
        "outcome": "sub_rules", "branch": "income_low", "sub_rules": ["require_guarantor"] },
      { "rule": "require_guarantor", "type": "constant",
        "path": ["credit_grade", "income_check", "require_guarantor"], "status": "ok",
        "start_ms": 0.538, "duration_ms": 0.011, "value": true, "outcome": "result" },
      { "rule": "max_amount_b", "type": "lookup", "path": ["credit_grade", "max_amount_b"],
        "status": "ok", "start_ms": 0.557, "duration_ms": 0.026, "value": 300000, "outcome": "result" }
    ]
  }
}
```
(Some `logs` are left out.)

### Trace

Every response, whether it succeeded or failed, has a `trace`:

| Field                      | Meaning                                                       |
|----------------------------|---------------------------------------------------------------|
| `trace_id`                 | OpenTelemetry trace id (only when trace export is on)         |
| `started_at_unix_ms`       | Wall-clock start of the evaluation                            |
| `duration_ms`              | Total time                                                    |
| `steps[].rule` / `type`    | Rule id and rule type, in the order they ran (depth first)    |
| `steps[].path`             | Rule ids from the entry rule down to this one                 |
| `steps[].status`           | `ok`, `skipped` (a `when` was false) or `failed`              |
| `steps[].start_ms`         | Offset from the start of the evaluation                       |
| `steps[].duration_ms`      | Time spent in the rule's conditions and `evaluate`            |
| `steps[].value`            | The value the rule gave                                       |
| `steps[].outcome`          | `result` or `sub_rules`                                       |
| `steps[].branch` / `sub_rules` | The `branches` key that matched and the sub-rules it ran  |
| `steps[].logs`             | Messages the rule wrote, and why it was skipped               |
| `steps[].error`            | Why the step failed (only on a failed step)                   |

Times are in milliseconds, rounded to the microsecond.

### Logging from a rule

```rust
ctx.debug("...");
ctx.info(format!("score {score}"));
ctx.warn("field missing, using default");
ctx.error("upstream returned 503, using cached value");
```

Each message is added to that rule's `logs` in the response and also written
to the server log. A message at `error` level does **not** stop the
evaluation. To fail it, return `Err(..)`: the step gets `"status": "failed"`
and an `error`.

### Errors and timeouts

An unknown `rule_set` returns 404. A failing or panicking rule returns 500. An
evaluation that runs longer than its `timeout_ms` (or `default_timeout_ms`,
30 s when not set) returns 504. The body holds `rule_set`, `error`, the
`results` given before the failure, and the `trace` up to it:

```json
{
  "rule_set": "loan_approval",
  "error": "rule `credit_grade` failed: field `applicant.credit_score` is missing",
  "results": [ { "rule": "eligibility", "path": ["eligibility"], "value": true } ],
  "trace": { "...": "..." }
}
```

A rule that awaits (HTTP call, DB query, ...) is cancelled at that `.await`
on timeout. A rule that loops without awaiting should call
`ctx.check_deadline()?` in the loop. Each evaluation runs in its own task, so
a rule that panics fails only its own evaluation.

## OpenTelemetry

Logs always go to stdout. Traces and metrics are exported over OTLP once an
endpoint is set, exactly as in workflow-engine:

```sh
OTEL_EXPORTER_OTLP_ENDPOINT=http://localhost:4318 cargo run                 # OTLP/HTTP
OTEL_EXPORTER_OTLP_ENDPOINT=http://localhost:4317 \
  OTEL_EXPORTER_OTLP_PROTOCOL=grpc cargo run                                 # OTLP/gRPC
```

Also `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT`, `OTEL_EXPORTER_OTLP_METRICS_ENDPOINT`,
`OTEL_EXPORTER_OTLP_HEADERS`, `OTEL_SERVICE_NAME` (default `rule-engine`),
`OTEL_RESOURCE_ATTRIBUTES` and `OTEL_SDK_DISABLED=true`.

**Traces.**

```
POST /evaluate                http.route, http.response.status_code
└─ rule_set loan_approval     rules.rule_set, rules.result, rules.steps, rules.results
   ├─ rule eligibility        rules.rule.id/type/path/status/value/outcome/branch
   ├─ rule credit_grade       (ctx.info/warn/... messages are span events)
   ├─ rule income_check
   └─ ...
```

A failed rule, and its evaluation, get status `ERROR`. A W3C `traceparent`
header on the request joins the caller's trace, and the response's
`trace.trace_id` gives the trace id.

**Metrics.**

| Metric                      | Type           | Attributes                                 |
|-----------------------------|----------------|--------------------------------------------|
| `rules.evaluations`         | counter        | `rule_set`, `result` (`ok`, `error`, `timeout`) |
| `rules.evaluation.duration` | histogram (ms) | `rule_set`, `result`                       |
| `rules.rule.duration`       | histogram (ms) | `rule_set`, `rule`, `status`               |

## Development

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt
```
