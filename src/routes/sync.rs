use axum::Json;
use axum::extract::{Query, State};
use chrono::{Duration, Utc};
use serde::Deserialize;

use crate::domain::events::{
    BatchSyncRequest, BatchSyncResponse, SyncSnapshotResponse, validate_batch_sync,
};
use crate::error::AppError;
use crate::routes::AppState;

#[derive(Debug, Deserialize)]
pub struct SnapshotQuery {
    pub days: Option<i64>,
}

pub async fn sync_batch(
    State(state): State<AppState>,
    Json(req): Json<BatchSyncRequest>,
) -> Result<Json<BatchSyncResponse>, AppError> {
    let validated = validate_batch_sync(req, Utc::now())?;

    let synced_water_ids = state.repo.upsert_water_logs(&validated.water_logs).await?;
    let synced_sleep_ids = state
        .repo
        .upsert_sleep_sessions(&validated.sleep_sessions)
        .await?;
    let synced_action_ids = state
        .repo
        .upsert_quick_action_logs(&validated.quick_action_logs)
        .await?;

    Ok(Json(BatchSyncResponse {
        synced_water_ids,
        synced_sleep_ids,
        synced_action_ids,
    }))
}

pub async fn sync_snapshot(
    State(state): State<AppState>,
    Query(query): Query<SnapshotQuery>,
) -> Result<Json<SyncSnapshotResponse>, AppError> {
    let days = query.days.unwrap_or(30).clamp(1, 365);
    let since = Utc::now() - Duration::days(days);
    let snapshot = state.repo.fetch_snapshot(since).await?;
    Ok(Json(snapshot))
}
