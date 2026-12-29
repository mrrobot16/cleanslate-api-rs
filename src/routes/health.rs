use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

use crate::routes::AppState;

#[derive(Debug, Serialize)]
struct HealthResponse {
    status: &'static str,
    service: &'static str,
    version: &'static str,
    uptime_seconds: u64,
    db: &'static str,
}

#[derive(Debug, Serialize)]
struct LiveResponse {
    status: &'static str,
}

pub async fn health(State(state): State<AppState>) -> Response {
    let uptime_seconds = state.started_at.elapsed().as_secs();

    match state.repo.ping().await {
        Ok(()) => (
            StatusCode::OK,
            Json(HealthResponse {
                status: "ok",
                service: "watch-tracker-api",
                version: env!("CARGO_PKG_VERSION"),
                uptime_seconds,
                db: "connected",
            }),
        )
            .into_response(),
        Err(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(HealthResponse {
                status: "degraded",
                service: "watch-tracker-api",
                version: env!("CARGO_PKG_VERSION"),
                uptime_seconds,
                db: "unreachable",
            }),
        )
            .into_response(),
    }
}

pub async fn health_live() -> impl IntoResponse {
    (StatusCode::OK, Json(LiveResponse { status: "ok" }))
}
