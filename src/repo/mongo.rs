use std::time::Duration;

use async_trait::async_trait;
use bson::doc;
use chrono::{DateTime, Utc};
use futures_util::TryStreamExt;
use mongodb::options::IndexOptions;
use mongodb::{Client, Database, IndexModel};

use crate::domain::events::{
    QuickActionLogDoc, SleepSessionDoc, SnapshotQuickActionLog, SnapshotSleepSession,
    SnapshotWaterLog, SyncSnapshotResponse, WaterLogDoc,
};
use crate::domain::food::{FoodEntryDoc, FoodParseResponse};
use crate::error::AppError;
use crate::repo::TrackerRepository;

const WATER_LOGS_COLLECTION: &str = "water_logs";
const SLEEP_SESSIONS_COLLECTION: &str = "sleep_sessions";
const QUICK_ACTION_LOGS_COLLECTION: &str = "quick_action_logs";
const FOOD_ENTRIES_COLLECTION: &str = "food_entries";

#[derive(Clone)]
pub struct MongoTrackerRepo {
    db: Database,
}

impl MongoTrackerRepo {
    pub async fn connect(uri: &str, db_name: &str) -> Result<Self, AppError> {
        let client = Client::with_uri_str(uri)
            .await
            .map_err(|e| AppError::Database(format!("failed to initialize mongodb client: {e}")))?;
        let db = client.database(db_name);
        Ok(Self { db })
    }

    pub async fn ensure_indexes(&self) -> Result<(), AppError> {
        let unique_client_id = IndexModel::builder()
            .keys(doc! { "client_id": 1 })
            .options(IndexOptions::builder().unique(true).build())
            .build();

        let timestamp_desc = IndexModel::builder().keys(doc! { "timestamp": -1 }).build();
        let start_time_desc = IndexModel::builder()
            .keys(doc! { "start_time": -1 })
            .build();
        let eaten_at_desc = IndexModel::builder().keys(doc! { "eaten_at": -1 }).build();

        self.db
            .collection::<WaterLogDoc>(WATER_LOGS_COLLECTION)
            .create_indexes([unique_client_id.clone(), timestamp_desc.clone()])
            .await
            .map_err(|e| AppError::Database(format!("water_logs indexes: {e}")))?;

        self.db
            .collection::<SleepSessionDoc>(SLEEP_SESSIONS_COLLECTION)
            .create_indexes([unique_client_id.clone(), start_time_desc])
            .await
            .map_err(|e| AppError::Database(format!("sleep_sessions indexes: {e}")))?;

        self.db
            .collection::<QuickActionLogDoc>(QUICK_ACTION_LOGS_COLLECTION)
            .create_indexes([unique_client_id.clone(), timestamp_desc])
            .await
            .map_err(|e| AppError::Database(format!("quick_action_logs indexes: {e}")))?;

        self.db
            .collection::<FoodEntryDoc>(FOOD_ENTRIES_COLLECTION)
            .create_indexes([unique_client_id, eaten_at_desc])
            .await
            .map_err(|e| AppError::Database(format!("food_entries indexes: {e}")))?;

        Ok(())
    }
}

#[async_trait]
impl TrackerRepository for MongoTrackerRepo {
    async fn ping(&self) -> Result<(), AppError> {
        let fut = self.db.run_command(doc! { "ping": 1 });
        match tokio::time::timeout(Duration::from_secs(3), fut).await {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(e)) => Err(AppError::Database(format!("mongodb ping failed: {e}"))),
            Err(_) => Err(AppError::Database("mongodb ping timed out".into())),
        }
    }

    async fn upsert_food_entry(&self, doc: &FoodEntryDoc) -> Result<(), AppError> {
        let coll = self.db.collection::<FoodEntryDoc>(FOOD_ENTRIES_COLLECTION);
        coll.replace_one(doc! { "client_id": &doc.client_id }, doc)
            .upsert(true)
            .await
            .map_err(|e| AppError::Database(format!("upsert food_entry failed: {e}")))?;
        Ok(())
    }

    async fn upsert_water_logs(&self, docs: &[WaterLogDoc]) -> Result<Vec<String>, AppError> {
        let coll = self.db.collection::<WaterLogDoc>(WATER_LOGS_COLLECTION);
        let mut ids = Vec::with_capacity(docs.len());
        for doc in docs {
            coll.replace_one(doc! { "client_id": &doc.client_id }, doc)
                .upsert(true)
                .await
                .map_err(|e| AppError::Database(format!("upsert water_log failed: {e}")))?;
            ids.push(doc.client_id.clone());
        }
        Ok(ids)
    }

    async fn upsert_sleep_sessions(
        &self,
        docs: &[SleepSessionDoc],
    ) -> Result<Vec<String>, AppError> {
        let coll = self
            .db
            .collection::<SleepSessionDoc>(SLEEP_SESSIONS_COLLECTION);
        let mut ids = Vec::with_capacity(docs.len());
        for doc in docs {
            coll.replace_one(doc! { "client_id": &doc.client_id }, doc)
                .upsert(true)
                .await
                .map_err(|e| AppError::Database(format!("upsert sleep_session failed: {e}")))?;
            ids.push(doc.client_id.clone());
        }
        Ok(ids)
    }

    async fn upsert_quick_action_logs(
        &self,
        docs: &[QuickActionLogDoc],
    ) -> Result<Vec<String>, AppError> {
        let coll = self
            .db
            .collection::<QuickActionLogDoc>(QUICK_ACTION_LOGS_COLLECTION);
        let mut ids = Vec::with_capacity(docs.len());
        for doc in docs {
            coll.replace_one(doc! { "client_id": &doc.client_id }, doc)
                .upsert(true)
                .await
                .map_err(|e| AppError::Database(format!("upsert quick_action_log failed: {e}")))?;
            ids.push(doc.client_id.clone());
        }
        Ok(ids)
    }

    async fn fetch_snapshot(&self, since: DateTime<Utc>) -> Result<SyncSnapshotResponse, AppError> {
        let since_bson = bson::DateTime::from_chrono(since);

        let water_docs: Vec<WaterLogDoc> = self
            .db
            .collection::<WaterLogDoc>(WATER_LOGS_COLLECTION)
            .find(doc! { "timestamp": { "$gte": since_bson } })
            .await
            .map_err(|e| AppError::Database(format!("find water_logs failed: {e}")))?
            .try_collect()
            .await
            .map_err(|e| AppError::Database(format!("collect water_logs failed: {e}")))?;

        let sleep_docs: Vec<SleepSessionDoc> = self
            .db
            .collection::<SleepSessionDoc>(SLEEP_SESSIONS_COLLECTION)
            .find(doc! { "start_time": { "$gte": since_bson } })
            .await
            .map_err(|e| AppError::Database(format!("find sleep_sessions failed: {e}")))?
            .try_collect()
            .await
            .map_err(|e| AppError::Database(format!("collect sleep_sessions failed: {e}")))?;

        let action_docs: Vec<QuickActionLogDoc> = self
            .db
            .collection::<QuickActionLogDoc>(QUICK_ACTION_LOGS_COLLECTION)
            .find(doc! { "timestamp": { "$gte": since_bson } })
            .await
            .map_err(|e| AppError::Database(format!("find quick_action_logs failed: {e}")))?
            .try_collect()
            .await
            .map_err(|e| AppError::Database(format!("collect quick_action_logs failed: {e}")))?;

        let food_docs: Vec<FoodEntryDoc> = self
            .db
            .collection::<FoodEntryDoc>(FOOD_ENTRIES_COLLECTION)
            .find(doc! { "eaten_at": { "$gte": since_bson } })
            .await
            .map_err(|e| AppError::Database(format!("find food_entries failed: {e}")))?
            .try_collect()
            .await
            .map_err(|e| AppError::Database(format!("collect food_entries failed: {e}")))?;

        Ok(SyncSnapshotResponse {
            water_logs: water_docs
                .into_iter()
                .map(|d| SnapshotWaterLog {
                    client_id: d.client_id,
                    timestamp: d.timestamp.to_chrono(),
                    sip_size: d.sip_size,
                    volume_ml: d.volume_ml,
                })
                .collect(),
            sleep_sessions: sleep_docs
                .into_iter()
                .map(|d| SnapshotSleepSession {
                    client_id: d.client_id,
                    start_time: d.start_time.to_chrono(),
                    end_time: d.end_time.map(|t| t.to_chrono()),
                })
                .collect(),
            quick_action_logs: action_docs
                .into_iter()
                .map(|d| SnapshotQuickActionLog {
                    client_id: d.client_id,
                    action_id: d.action_id,
                    action_name: d.action_name,
                    timestamp: d.timestamp.to_chrono(),
                })
                .collect(),
            food_entries: food_docs
                .into_iter()
                .map(|d| FoodParseResponse {
                    client_id: d.client_id,
                    raw_transcript: d.raw_transcript,
                    summary: d.summary,
                    eaten_at: d.eaten_at.to_chrono(),
                    estimated_calories: d.estimated_calories,
                    items: d.items,
                })
                .collect(),
        })
    }
}
