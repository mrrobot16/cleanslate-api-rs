use axum::Json;
use axum::extract::State;
use chrono::Utc;

use crate::domain::events::{BatchSyncRequest, BatchSyncResponse, validate_batch_sync};
use crate::error::AppError;
use crate::routes::AppState;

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
