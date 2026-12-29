use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use chrono::{DateTime, Utc};
use cleanslate_api_rs::auth::AuthToken;
use cleanslate_api_rs::domain::events::{
    BatchSyncResponse, QuickActionLogDoc, SleepSessionDoc, SnapshotQuickActionLog,
    SnapshotSleepSession, SnapshotWaterLog, SyncSnapshotResponse, WaterLogDoc,
};
use cleanslate_api_rs::domain::food::{
    FoodEntryDoc, FoodParseResponse, LlmFoodItem, LlmFoodProposal,
};
use cleanslate_api_rs::error::AppError;
use cleanslate_api_rs::repo::TrackerRepository;
use cleanslate_api_rs::routes::{AppState, build_router};
use cleanslate_api_rs::services::llm::LlmClient;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

const TEST_TOKEN: &str = "test-watch-token-123";

#[derive(Default)]
struct MockRepo {
    healthy: AtomicBool,
    food_entries: Mutex<HashMap<String, FoodEntryDoc>>,
    water_logs: Mutex<HashMap<String, WaterLogDoc>>,
    sleep_sessions: Mutex<HashMap<String, SleepSessionDoc>>,
    quick_action_logs: Mutex<HashMap<String, QuickActionLogDoc>>,
}

impl MockRepo {
    fn new(healthy: bool) -> Self {
        Self {
            healthy: AtomicBool::new(healthy),
            ..Default::default()
        }
    }
}

#[async_trait]
impl TrackerRepository for MockRepo {
    async fn ping(&self) -> Result<(), AppError> {
        if self.healthy.load(Ordering::SeqCst) {
            Ok(())
        } else {
            Err(AppError::Database("mock db unreachable".into()))
        }
    }

    async fn upsert_food_entry(&self, doc: &FoodEntryDoc) -> Result<(), AppError> {
        self.food_entries
            .lock()
            .unwrap()
            .insert(doc.client_id.clone(), doc.clone());
        Ok(())
    }

    async fn upsert_water_logs(&self, docs: &[WaterLogDoc]) -> Result<Vec<String>, AppError> {
        let mut map = self.water_logs.lock().unwrap();
        let mut ids = Vec::with_capacity(docs.len());
        for doc in docs {
            map.insert(doc.client_id.clone(), doc.clone());
            ids.push(doc.client_id.clone());
        }
        Ok(ids)
    }

    async fn upsert_sleep_sessions(
        &self,
        docs: &[SleepSessionDoc],
    ) -> Result<Vec<String>, AppError> {
        let mut map = self.sleep_sessions.lock().unwrap();
        let mut ids = Vec::with_capacity(docs.len());
        for doc in docs {
            map.insert(doc.client_id.clone(), doc.clone());
            ids.push(doc.client_id.clone());
        }
        Ok(ids)
    }

    async fn upsert_quick_action_logs(
        &self,
        docs: &[QuickActionLogDoc],
    ) -> Result<Vec<String>, AppError> {
        let mut map = self.quick_action_logs.lock().unwrap();
        let mut ids = Vec::with_capacity(docs.len());
        for doc in docs {
            map.insert(doc.client_id.clone(), doc.clone());
            ids.push(doc.client_id.clone());
        }
        Ok(ids)
    }

    async fn fetch_snapshot(
        &self,
        _since: DateTime<Utc>,
    ) -> Result<SyncSnapshotResponse, AppError> {
        let water_logs = self
            .water_logs
            .lock()
            .unwrap()
            .values()
            .map(|d| SnapshotWaterLog {
                client_id: d.client_id.clone(),
                timestamp: d.timestamp.to_chrono(),
                sip_size: d.sip_size,
                volume_ml: d.volume_ml,
            })
            .collect();
        let sleep_sessions = self
            .sleep_sessions
            .lock()
            .unwrap()
            .values()
            .map(|d| SnapshotSleepSession {
                client_id: d.client_id.clone(),
                start_time: d.start_time.to_chrono(),
                end_time: d.end_time.map(|t| t.to_chrono()),
            })
            .collect();
        let quick_action_logs = self
            .quick_action_logs
            .lock()
            .unwrap()
            .values()
            .map(|d| SnapshotQuickActionLog {
                client_id: d.client_id.clone(),
                action_id: d.action_id.clone(),
                action_name: d.action_name.clone(),
                timestamp: d.timestamp.to_chrono(),
            })
            .collect();
        let food_entries = self
            .food_entries
            .lock()
            .unwrap()
            .values()
            .map(|d| FoodParseResponse {
                client_id: d.client_id.clone(),
                raw_transcript: d.raw_transcript.clone(),
                summary: d.summary.clone(),
                eaten_at: d.eaten_at.to_chrono(),
                estimated_calories: d.estimated_calories,
                items: d.items.clone(),
            })
            .collect();
        Ok(SyncSnapshotResponse {
            water_logs,
            sleep_sessions,
            quick_action_logs,
            food_entries,
        })
    }
}

struct MockLlm {
    proposal: LlmFoodProposal,
}

#[async_trait]
impl LlmClient for MockLlm {
    async fn parse_food_audio(
        &self,
        _audio_bytes: &[u8],
        _recorded_at: DateTime<Utc>,
        _timezone: Option<&str>,
    ) -> Result<LlmFoodProposal, AppError> {
        Ok(self.proposal.clone())
    }

    async fn parse_food_text(
        &self,
        _text: &str,
        _recorded_at: DateTime<Utc>,
        _timezone: Option<&str>,
    ) -> Result<LlmFoodProposal, AppError> {
        Ok(self.proposal.clone())
    }
}

fn default_proposal(eaten_at: Option<String>) -> LlmFoodProposal {
    LlmFoodProposal {
        raw_transcript: "I had two eggs and toast".into(),
        summary: "2 eggs, 1 slice toast".into(),
        eaten_at,
        estimated_calories: 340.0,
        items: vec![LlmFoodItem {
            name: "Eggs".into(),
            quantity: "2 large".into(),
            calories: 180.0,
        }],
    }
}

fn build_test_app(
    repo: Arc<MockRepo>,
    proposal: LlmFoodProposal,
    max_audio_bytes: usize,
) -> axum::Router {
    let state = AppState {
        repo,
        llm: Arc::new(MockLlm { proposal }),
        auth_token: AuthToken::new(TEST_TOKEN.to_string()),
        max_audio_bytes,
        started_at: Instant::now(),
    };
    build_router(state)
}

fn build_multipart_body(
    boundary: &str,
    client_id: &str,
    recorded_at: &str,
    audio: &[u8],
) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(b"Content-Disposition: form-data; name=\"client_id\"\r\n\r\n");
    body.extend_from_slice(client_id.as_bytes());
    body.extend_from_slice(b"\r\n");

    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(b"Content-Disposition: form-data; name=\"recorded_at\"\r\n\r\n");
    body.extend_from_slice(recorded_at.as_bytes());
    body.extend_from_slice(b"\r\n");

    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"audio\"; filename=\"meal.m4a\"\r\nContent-Type: audio/mp4\r\n\r\n",
    );
    body.extend_from_slice(audio);
    body.extend_from_slice(b"\r\n");

    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    body
}

#[tokio::test]
async fn health_live_and_health_endpoints() {
    let repo = Arc::new(MockRepo::new(true));
    let app = build_test_app(repo.clone(), default_proposal(None), 1024);

    let live_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/health/live")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(live_resp.status(), StatusCode::OK);

    let ok_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_resp.status(), StatusCode::OK);
    let ok_body: Value =
        serde_json::from_slice(&ok_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(ok_body["status"], "ok");
    assert_eq!(ok_body["db"], "connected");

    repo.healthy.store(false, Ordering::SeqCst);
    let degraded_resp = app
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(degraded_resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    let degraded_body: Value = serde_json::from_slice(
        &degraded_resp
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes(),
    )
    .unwrap();
    assert_eq!(degraded_body["status"], "degraded");
    assert_eq!(degraded_body["db"], "unreachable");
}

#[tokio::test]
async fn protected_routes_require_valid_bearer_token() {
    let repo = Arc::new(MockRepo::new(true));
    let app = build_test_app(repo, default_proposal(None), 1024);

    let no_auth = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/sync/batch")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(no_auth.status(), StatusCode::UNAUTHORIZED);

    let bad_auth = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/sync/batch")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, "Bearer wrong-token")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_auth.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn food_parse_rejects_oversized_audio_with_413() {
    let repo = Arc::new(MockRepo::new(true));
    let app = build_test_app(repo, default_proposal(None), 16);

    let boundary = "TESTBOUNDARY123";
    let body = build_multipart_body(
        boundary,
        &Uuid::new_v4().to_string(),
        "2026-12-28T20:00:00Z",
        &[0u8; 32],
    );

    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/food/parse")
                .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn food_parse_falls_back_out_of_bounds_eaten_at_and_persists() {
    let repo = Arc::new(MockRepo::new(true));
    let proposal = default_proposal(Some("2020-01-01T00:00:00Z".into()));
    let app = build_test_app(repo.clone(), proposal, 1024);

    let client_id = Uuid::new_v4();
    let recorded_at = "2026-12-28T20:00:00Z";
    let boundary = "TESTBOUNDARY456";
    let body = build_multipart_body(boundary, &client_id.to_string(), recorded_at, b"fake-m4a");

    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/food/parse")
                .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let parsed: FoodParseResponse =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(parsed.client_id, client_id.to_string());
    assert_eq!(parsed.eaten_at.to_rfc3339(), "2026-12-28T20:00:00+00:00");
    assert_eq!(repo.food_entries.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn sync_batch_is_idempotent_by_client_id() {
    let repo = Arc::new(MockRepo::new(true));
    let app = build_test_app(repo.clone(), default_proposal(None), 1024);

    let water_id = Uuid::new_v4();
    let sleep_id = Uuid::new_v4();
    let action_log_id = Uuid::new_v4();
    let action_id = Uuid::new_v4();

    let payload = json!({
        "water_logs": [{
            "client_id": water_id,
            "timestamp": "2026-12-28T20:00:00Z",
            "sip_size": "medium",
            "volume_ml": 60.0
        }],
        "sleep_sessions": [{
            "client_id": sleep_id,
            "start_time": "2026-12-28T04:00:00Z",
            "end_time": "2026-12-28T11:30:00Z"
        }],
        "quick_action_logs": [{
            "client_id": action_log_id,
            "action_id": action_id,
            "action_name": "Coffee",
            "timestamp": "2026-12-28T13:00:00Z"
        }]
    })
    .to_string();

    for _ in 0..2 {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/sync/batch")
                    .header(header::AUTHORIZATION, format!("Bearer {TEST_TOKEN}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(payload.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: BatchSyncResponse =
            serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
        assert_eq!(body.synced_water_ids, vec![water_id.to_string()]);
        assert_eq!(body.synced_sleep_ids, vec![sleep_id.to_string()]);
        assert_eq!(body.synced_action_ids, vec![action_log_id.to_string()]);
    }

    assert_eq!(repo.water_logs.lock().unwrap().len(), 1);
    assert_eq!(repo.sleep_sessions.lock().unwrap().len(), 1);
    assert_eq!(repo.quick_action_logs.lock().unwrap().len(), 1);
}
