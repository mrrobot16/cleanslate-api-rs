use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::json;

use crate::domain::food::LlmFoodProposal;
use crate::error::AppError;

#[async_trait]
pub trait LlmClient: Send + Sync {
    async fn parse_food_audio(
        &self,
        audio_bytes: &[u8],
        recorded_at: DateTime<Utc>,
        timezone: Option<&str>,
    ) -> Result<LlmFoodProposal, AppError>;

    async fn parse_food_text(
        &self,
        text: &str,
        recorded_at: DateTime<Utc>,
        timezone: Option<&str>,
    ) -> Result<LlmFoodProposal, AppError>;
}

#[derive(Clone)]
pub struct GeminiLlmClient {
    http: reqwest::Client,
    api_key: String,
    base_url: String,
    model: String,
}

impl GeminiLlmClient {
    pub fn new(api_key: String, base_url: String, model: String) -> Self {
        Self {
            http: reqwest::Client::new(),
            api_key,
            base_url: base_url.trim_end_matches('/').to_string(),
            model,
        }
    }
}

#[derive(Debug, Deserialize)]
struct GeminiResponse {
    candidates: Option<Vec<GeminiCandidate>>,
}

#[derive(Debug, Deserialize)]
struct GeminiCandidate {
    content: Option<GeminiContent>,
}

#[derive(Debug, Deserialize)]
struct GeminiContent {
    parts: Option<Vec<GeminiPart>>,
}

#[derive(Debug, Deserialize)]
struct GeminiPart {
    text: Option<String>,
}

#[async_trait]
impl LlmClient for GeminiLlmClient {
    async fn parse_food_audio(
        &self,
        audio_bytes: &[u8],
        recorded_at: DateTime<Utc>,
        timezone: Option<&str>,
    ) -> Result<LlmFoodProposal, AppError> {
        let tz = timezone.unwrap_or("UTC");
        let prompt = format!(
            "Transcribe the attached voice note describing a meal and return ONLY valid JSON matching this schema:\n\
             {{\"raw_transcript\": string, \"summary\": string, \"eaten_at\": RFC3339 UTC timestamp string or null, \"estimated_calories\": number, \"items\": [{{\"name\": string, \"quantity\": string, \"calories\": number}}]}}.\n\
             The recording was made at {recorded_at} (user timezone: {tz}). \
             If the speaker mentions when they ate (e.g. '20 minutes ago'), compute eaten_at in UTC RFC3339; otherwise set eaten_at to null.",
            recorded_at = recorded_at.to_rfc3339(),
        );

        let audio_b64 = STANDARD.encode(audio_bytes);

        let body = json!({
            "contents": [{
                "parts": [
                    { "text": prompt },
                    {
                        "inlineData": {
                            "mimeType": "audio/mp4",
                            "data": audio_b64
                        }
                    }
                ]
            }],
            "generationConfig": {
                "responseMimeType": "application/json"
            }
        });

        let url = format!(
            "{}/v1beta/models/{}:generateContent",
            self.base_url, self.model
        );

        let resp = self
            .http
            .post(&url)
            .query(&[("key", &self.api_key)])
            .json(&body)
            .send()
            .await
            .map_err(|e| AppError::UpstreamLlm(format!("request failed: {e}")))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(AppError::UpstreamLlm(format!(
                "upstream returned {status}: {text}"
            )));
        }

        let parsed: GeminiResponse = resp
            .json()
            .await
            .map_err(|e| AppError::UpstreamLlm(format!("invalid response envelope: {e}")))?;

        let raw_json = parsed
            .candidates
            .and_then(|mut c| c.pop())
            .and_then(|c| c.content)
            .and_then(|c| c.parts)
            .and_then(|parts| parts.into_iter().find_map(|p| p.text))
            .ok_or_else(|| AppError::UpstreamLlm("empty candidate text from llm".into()))?;

        serde_json::from_str::<LlmFoodProposal>(&raw_json)
            .map_err(|e| AppError::UpstreamLlm(format!("invalid proposal json: {e}")))
    }

    async fn parse_food_text(
        &self,
        text: &str,
        recorded_at: DateTime<Utc>,
        timezone: Option<&str>,
    ) -> Result<LlmFoodProposal, AppError> {
        let tz = timezone.unwrap_or("UTC");
        let prompt = format!(
            "Parse the following meal note and return ONLY valid JSON matching this schema:\n\
             {{\"raw_transcript\": string, \"summary\": string, \"eaten_at\": RFC3339 UTC timestamp string or null, \"estimated_calories\": number, \"items\": [{{\"name\": string, \"quantity\": string, \"calories\": number}}]}}.\n\
             The note was logged at {recorded_at} (user timezone: {tz}). \
             Set raw_transcript to the original meal note. If a time is mentioned, compute eaten_at in UTC RFC3339; otherwise set eaten_at to null.\n\n\
             Meal note:\n{text}",
            recorded_at = recorded_at.to_rfc3339(),
        );

        let body = json!({
            "contents": [{
                "parts": [
                    { "text": prompt }
                ]
            }],
            "generationConfig": {
                "responseMimeType": "application/json"
            }
        });

        let url = format!(
            "{}/v1beta/models/{}:generateContent",
            self.base_url, self.model
        );

        let resp = self
            .http
            .post(&url)
            .query(&[("key", &self.api_key)])
            .json(&body)
            .send()
            .await
            .map_err(|e| AppError::UpstreamLlm(format!("request failed: {e}")))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let err_text = resp.text().await.unwrap_or_default();
            return Err(AppError::UpstreamLlm(format!(
                "upstream returned {status}: {err_text}"
            )));
        }

        let parsed: GeminiResponse = resp
            .json()
            .await
            .map_err(|e| AppError::UpstreamLlm(format!("invalid response envelope: {e}")))?;

        let raw_json = parsed
            .candidates
            .and_then(|mut c| c.pop())
            .and_then(|c| c.content)
            .and_then(|c| c.parts)
            .and_then(|parts| parts.into_iter().find_map(|p| p.text))
            .ok_or_else(|| AppError::UpstreamLlm("empty candidate text from llm".into()))?;

        serde_json::from_str::<LlmFoodProposal>(&raw_json)
            .map_err(|e| AppError::UpstreamLlm(format!("invalid proposal json: {e}")))
    }
}
