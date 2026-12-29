use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::AppError;

pub const MIN_WATER_VOLUME_ML: f64 = 1.0;
pub const MAX_WATER_VOLUME_ML: f64 = 2000.0;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SipSize {
    Small,
    Medium,
    Large,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WaterLogInput {
    pub client_id: Uuid,
    pub timestamp: DateTime<Utc>,
    pub sip_size: SipSize,
    pub volume_ml: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WaterLogDoc {
    pub client_id: String,
    pub timestamp: bson::DateTime,
    pub sip_size: SipSize,
    pub volume_ml: f64,
    pub created_at: bson::DateTime,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SleepSessionInput {
    pub client_id: Uuid,
    pub start_time: DateTime<Utc>,
    pub end_time: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SleepSessionDoc {
    pub client_id: String,
    pub start_time: bson::DateTime,
    pub end_time: Option<bson::DateTime>,
    pub duration_seconds: Option<i64>,
    pub updated_at: bson::DateTime,
}

#[derive(Debug, Clone, Deserialize)]
pub struct QuickActionLogInput {
    pub client_id: Uuid,
    pub action_id: Uuid,
    pub action_name: String,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct QuickActionLogDoc {
    pub client_id: String,
    pub action_id: String,
    pub action_name: String,
    pub timestamp: bson::DateTime,
    pub created_at: bson::DateTime,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct BatchSyncRequest {
    #[serde(default)]
    pub water_logs: Vec<WaterLogInput>,
    #[serde(default)]
    pub sleep_sessions: Vec<SleepSessionInput>,
    #[serde(default)]
    pub quick_action_logs: Vec<QuickActionLogInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BatchSyncResponse {
    pub synced_water_ids: Vec<String>,
    pub synced_sleep_ids: Vec<String>,
    pub synced_action_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SnapshotWaterLog {
    pub client_id: String,
    pub timestamp: DateTime<Utc>,
    pub sip_size: SipSize,
    pub volume_ml: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SnapshotSleepSession {
    pub client_id: String,
    pub start_time: DateTime<Utc>,
    pub end_time: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SnapshotQuickActionLog {
    pub client_id: String,
    pub action_id: String,
    pub action_name: String,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SyncSnapshotResponse {
    pub water_logs: Vec<SnapshotWaterLog>,
    pub sleep_sessions: Vec<SnapshotSleepSession>,
    pub quick_action_logs: Vec<SnapshotQuickActionLog>,
    pub food_entries: Vec<crate::domain::food::FoodParseResponse>,
}

#[derive(Debug, Clone)]
pub struct ValidatedBatchSync {
    pub water_logs: Vec<WaterLogDoc>,
    pub sleep_sessions: Vec<SleepSessionDoc>,
    pub quick_action_logs: Vec<QuickActionLogDoc>,
}

pub fn validate_batch_sync(
    req: BatchSyncRequest,
    now: DateTime<Utc>,
) -> Result<ValidatedBatchSync, AppError> {
    let now_bson = bson::DateTime::from_chrono(now);

    let mut water_logs = Vec::with_capacity(req.water_logs.len());
    for item in req.water_logs {
        if !item.volume_ml.is_finite()
            || !(MIN_WATER_VOLUME_ML..=MAX_WATER_VOLUME_ML).contains(&item.volume_ml)
        {
            return Err(AppError::BadRequest(format!(
                "water log {} volume_ml must be between {} and {}",
                item.client_id, MIN_WATER_VOLUME_ML, MAX_WATER_VOLUME_ML
            )));
        }
        water_logs.push(WaterLogDoc {
            client_id: item.client_id.to_string(),
            timestamp: bson::DateTime::from_chrono(item.timestamp),
            sip_size: item.sip_size,
            volume_ml: item.volume_ml,
            created_at: now_bson,
        });
    }

    let mut sleep_sessions = Vec::with_capacity(req.sleep_sessions.len());
    for item in req.sleep_sessions {
        let (end_time, duration_seconds) = match item.end_time {
            Some(end) => {
                if end < item.start_time {
                    return Err(AppError::BadRequest(format!(
                        "sleep session {} end_time must be >= start_time",
                        item.client_id
                    )));
                }
                let dur = (end - item.start_time).num_seconds();
                (Some(bson::DateTime::from_chrono(end)), Some(dur))
            }
            None => (None, None),
        };
        sleep_sessions.push(SleepSessionDoc {
            client_id: item.client_id.to_string(),
            start_time: bson::DateTime::from_chrono(item.start_time),
            end_time,
            duration_seconds,
            updated_at: now_bson,
        });
    }

    let mut quick_action_logs = Vec::with_capacity(req.quick_action_logs.len());
    for item in req.quick_action_logs {
        let action_name = item.action_name.trim().to_string();
        if action_name.is_empty() {
            return Err(AppError::BadRequest(format!(
                "quick action log {} action_name must not be empty",
                item.client_id
            )));
        }
        quick_action_logs.push(QuickActionLogDoc {
            client_id: item.client_id.to_string(),
            action_id: item.action_id.to_string(),
            action_name,
            timestamp: bson::DateTime::from_chrono(item.timestamp),
            created_at: now_bson,
        });
    }

    Ok(ValidatedBatchSync {
        water_logs,
        sleep_sessions,
        quick_action_logs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn validates_well_formed_batch() {
        let now = ts("2026-12-28T20:00:00Z");
        let req = BatchSyncRequest {
            water_logs: vec![WaterLogInput {
                client_id: Uuid::new_v4(),
                timestamp: now,
                sip_size: SipSize::Medium,
                volume_ml: 60.0,
            }],
            sleep_sessions: vec![SleepSessionInput {
                client_id: Uuid::new_v4(),
                start_time: ts("2026-12-28T04:00:00Z"),
                end_time: Some(ts("2026-12-28T11:30:00Z")),
            }],
            quick_action_logs: vec![QuickActionLogInput {
                client_id: Uuid::new_v4(),
                action_id: Uuid::new_v4(),
                action_name: "  Coffee  ".into(),
                timestamp: now,
            }],
        };

        let validated = validate_batch_sync(req, now).unwrap();
        assert_eq!(validated.water_logs.len(), 1);
        assert_eq!(validated.sleep_sessions[0].duration_seconds, Some(27000));
        assert_eq!(validated.quick_action_logs[0].action_name, "Coffee");
    }

    #[test]
    fn rejects_out_of_bounds_water_volume() {
        let now = ts("2026-12-28T20:00:00Z");
        for bad_vol in [0.0, -10.0, 2000.1, f64::NAN] {
            let req = BatchSyncRequest {
                water_logs: vec![WaterLogInput {
                    client_id: Uuid::new_v4(),
                    timestamp: now,
                    sip_size: SipSize::Small,
                    volume_ml: bad_vol,
                }],
                ..Default::default()
            };
            assert!(matches!(
                validate_batch_sync(req, now),
                Err(AppError::BadRequest(_))
            ));
        }
    }

    #[test]
    fn rejects_sleep_end_before_start() {
        let now = ts("2026-12-28T20:00:00Z");
        let req = BatchSyncRequest {
            sleep_sessions: vec![SleepSessionInput {
                client_id: Uuid::new_v4(),
                start_time: ts("2026-12-28T10:00:00Z"),
                end_time: Some(ts("2026-12-28T09:00:00Z")),
            }],
            ..Default::default()
        };
        assert!(matches!(
            validate_batch_sync(req, now),
            Err(AppError::BadRequest(_))
        ));
    }

    #[test]
    fn rejects_empty_quick_action_name() {
        let now = ts("2026-12-28T20:00:00Z");
        let req = BatchSyncRequest {
            quick_action_logs: vec![QuickActionLogInput {
                client_id: Uuid::new_v4(),
                action_id: Uuid::new_v4(),
                action_name: "   ".into(),
                timestamp: now,
            }],
            ..Default::default()
        };
        assert!(matches!(
            validate_batch_sync(req, now),
            Err(AppError::BadRequest(_))
        ));
    }
}
