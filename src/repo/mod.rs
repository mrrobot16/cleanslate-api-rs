pub mod mongo;

use async_trait::async_trait;

use crate::domain::events::{QuickActionLogDoc, SleepSessionDoc, WaterLogDoc};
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
}
