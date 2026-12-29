pub mod food;
pub mod health;
pub mod sync;

use std::sync::Arc;
use std::time::Instant;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::middleware;
use axum::routing::{get, post};
use tower_http::trace::{
    DefaultMakeSpan, DefaultOnFailure, DefaultOnRequest, DefaultOnResponse, TraceLayer,
};
use tracing::Level;

use crate::auth::{AuthToken, require_bearer_auth};
use crate::repo::TrackerRepository;
use crate::services::llm::LlmClient;

#[derive(Clone)]
pub struct AppState {
    pub repo: Arc<dyn TrackerRepository>,
    pub llm: Arc<dyn LlmClient>,
    pub auth_token: AuthToken,
    pub max_audio_bytes: usize,
    pub started_at: Instant,
}

pub fn build_router(state: AppState) -> Router {
    let protected = Router::new()
        .route("/api/v1/food/parse", post(food::parse_food))
        .route("/api/v1/food/text", post(food::parse_food_text))
        .route("/api/v1/sync/batch", post(sync::sync_batch))
        .route("/api/v1/sync/snapshot", get(sync::sync_snapshot))
        .layer(middleware::from_fn_with_state(
            state.auth_token.clone(),
            require_bearer_auth,
        ))
        // Allow multipart overhead above max_audio_bytes so handler can return 413 cleanly.
        .layer(DefaultBodyLimit::max(
            state.max_audio_bytes.saturating_add(2 * 1024 * 1024),
        ));

    let trace_layer = TraceLayer::new_for_http()
        .make_span_with(DefaultMakeSpan::new().level(Level::INFO))
        .on_request(DefaultOnRequest::new().level(Level::INFO))
        .on_response(DefaultOnResponse::new().level(Level::INFO))
        .on_failure(DefaultOnFailure::new().level(Level::ERROR));

    Router::new()
        .route("/health", get(health::health))
        .route("/health/live", get(health::health_live))
        .merge(protected)
        .layer(trace_layer)
        .with_state(state)
}
