use axum::Json;
use axum::extract::{Multipart, State};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use uuid::Uuid;

use crate::domain::food::{FoodParseResponse, validate_food_proposal};
use crate::error::AppError;
use crate::routes::AppState;

#[derive(Debug, Deserialize)]
pub struct FoodTextRequest {
    pub client_id: Option<Uuid>,
    pub text: String,
    pub recorded_at: Option<DateTime<Utc>>,
    pub timezone: Option<String>,
}

pub async fn parse_food_text(
    State(state): State<AppState>,
    Json(req): Json<FoodTextRequest>,
) -> Result<Json<FoodParseResponse>, AppError> {
    let text = req.text.trim();
    if text.is_empty() {
        return Err(AppError::BadRequest("text must not be empty".into()));
    }

    let now = Utc::now();
    let client_id = req.client_id.unwrap_or_else(Uuid::new_v4);
    let recorded_at = req.recorded_at.unwrap_or(now);

    let proposal = state
        .llm
        .parse_food_text(text, recorded_at, req.timezone.as_deref())
        .await?;

    let (doc, response) = validate_food_proposal(client_id, recorded_at, proposal, now)?;
    state.repo.upsert_food_entry(&doc).await?;

    Ok(Json(response))
}

pub async fn parse_food(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Result<Json<FoodParseResponse>, AppError> {
    let mut client_id_raw: Option<String> = None;
    let mut recorded_at_raw: Option<String> = None;
    let mut timezone: Option<String> = None;
    let mut audio_bytes: Option<Vec<u8>> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("invalid multipart payload: {e}")))?
    {
        let name = field.name().unwrap_or_default().to_string();
        match name.as_str() {
            "client_id" => {
                let text = field
                    .text()
                    .await
                    .map_err(|e| AppError::BadRequest(format!("invalid client_id: {e}")))?;
                client_id_raw = Some(text);
            }
            "recorded_at" => {
                let text = field
                    .text()
                    .await
                    .map_err(|e| AppError::BadRequest(format!("invalid recorded_at: {e}")))?;
                recorded_at_raw = Some(text);
            }
            "timezone" => {
                let text = field
                    .text()
                    .await
                    .map_err(|e| AppError::BadRequest(format!("invalid timezone: {e}")))?;
                let trimmed = text.trim().to_string();
                if !trimmed.is_empty() {
                    timezone = Some(trimmed);
                }
            }
            "audio" => {
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|e| AppError::BadRequest(format!("invalid audio field: {e}")))?;
                if bytes.len() > state.max_audio_bytes {
                    return Err(AppError::PayloadTooLarge(format!(
                        "audio exceeds maximum size of {} bytes",
                        state.max_audio_bytes
                    )));
                }
                audio_bytes = Some(bytes.to_vec());
            }
            _ => {}
        }
    }

    let client_id = client_id_raw
        .as_deref()
        .ok_or_else(|| AppError::BadRequest("missing client_id field".into()))?
        .trim()
        .parse::<Uuid>()
        .map_err(|_| AppError::BadRequest("client_id must be a valid UUID".into()))?;

    let recorded_at = recorded_at_raw
        .as_deref()
        .ok_or_else(|| AppError::BadRequest("missing recorded_at field".into()))?
        .trim();
    let recorded_at = DateTime::parse_from_rfc3339(recorded_at)
        .map_err(|_| AppError::BadRequest("recorded_at must be a valid RFC3339 timestamp".into()))?
        .with_timezone(&Utc);

    let audio = audio_bytes.ok_or_else(|| AppError::BadRequest("missing audio field".into()))?;
    if audio.is_empty() {
        return Err(AppError::BadRequest("audio file must not be empty".into()));
    }
    if audio.len() > state.max_audio_bytes {
        return Err(AppError::PayloadTooLarge(format!(
            "audio exceeds maximum size of {} bytes",
            state.max_audio_bytes
        )));
    }

    let proposal = state
        .llm
        .parse_food_audio(&audio, recorded_at, timezone.as_deref())
        .await?;

    let (doc, response) = validate_food_proposal(client_id, recorded_at, proposal, Utc::now())?;
    state.repo.upsert_food_entry(&doc).await?;

    Ok(Json(response))
}
