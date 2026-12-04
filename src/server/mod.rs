//! HTTP interface.
//!
//! | Method | Path                       | Body / result                                |
//! |--------|----------------------------|----------------------------------------------|
//! | GET    | `/health`                  |                                              |
//! | GET    | `/rule-sets`               | list of rule sets                            |
//! | GET    | `/rule-sets/{name}`        | full definition of one rule set              |
//! | POST   | `/evaluate`                | `{ "rule_set": "<name>", "request": {..} }`  |
//! | GET    | `/swagger-ui`              | Swagger UI                                   |
//! | GET    | `/api-docs/openapi.json`   | OpenAPI document                             |
//!
//! Set `CORS_ALLOW_ORIGINS` (see [`cors_layer`]) to let a UI on another
//! origin call the API from the browser.
//!
//! Every request gets a tracing span (exported to OpenTelemetry when that is
//! on). A W3C `traceparent` header on the request makes it part of the
//! caller's trace.
//!
//! | File            | What                                     |
//! |-----------------|------------------------------------------|
//! | `handlers.rs`   | One handler per endpoint                 |
//! | `openapi.rs`    | The OpenAPI document and Swagger UI path |
//! | `cors.rs`       | CORS for UIs on other origins            |
//! | `http_trace.rs` | A tracing span per request               |

mod cors;
mod handlers;
mod http_trace;
mod openapi;

use std::sync::Arc;

use axum::{
    routing::{get, post},
    Router,
};
use tower_http::trace::TraceLayer;
use utoipa::OpenApi as _;
use utoipa_swagger_ui::SwaggerUi;

pub use cors::cors_layer;
pub use openapi::{ApiDoc, OPENAPI_PATH, SWAGGER_UI_PATH};

use crate::engine::Engine;
use handlers::{evaluate, get_rule_set, health, list_rule_sets};
use http_trace::{make_request_span, record_response};

pub fn router(engine: Arc<Engine>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/rule-sets", get(list_rule_sets))
        .route("/rule-sets/{name}", get(get_rule_set))
        .route("/evaluate", post(evaluate))
        .with_state(engine)
        .merge(SwaggerUi::new(SWAGGER_UI_PATH).url(OPENAPI_PATH, ApiDoc::openapi()))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(make_request_span)
                .on_response(record_response),
        )
}
