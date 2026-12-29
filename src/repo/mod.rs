pub mod mongo;

use async_trait::async_trait;
use chrono::{DateTime, Utc};

use crate::domain::events::{
    QuickActionLogDoc, SleepSessionDoc, SyncSnapshotResponse, WaterLogDoc,
};
use crate::domain::food::FoodEntryDoc;
use crate::error::AppError;

#[async_trait]
pub trait TrackerRepository: Send + Sync {
    async fn ping(&self) -> Result<(), AppError>;
    async fn upsert_food_entry(&self, doc: &FoodEntryDoc) -> Result<(), AppError>;
    async fn upsert_water_logs(&self, docs: &[WaterLogDoc]) -> Result<Vec<String>, AppError>;
    async fn upsert_sleep_sessions(
        &self,
        docs: &[SleepSessionDoc],
    ) -> Result<Vec<String>, AppError>;
    async fn upsert_quick_action_logs(
        &self,
        docs: &[QuickActionLogDoc],
    ) -> Result<Vec<String>, AppError>;
    async fn fetch_snapshot(&self, since: DateTime<Utc>) -> Result<SyncSnapshotResponse, AppError>;
}
