use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::AppError;

pub const MAX_ESTIMATED_CALORIES: f64 = 5000.0;
pub const MAX_ITEM_CALORIES: f64 = 3000.0;
pub const MAX_FOOD_ITEMS: usize = 25;
pub const EATEN_AT_WINDOW_HOURS: i64 = 48;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct LlmFoodItem {
    pub name: String,
    pub quantity: String,
    pub calories: f64,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct LlmFoodProposal {
    pub raw_transcript: String,
    pub summary: String,
    pub eaten_at: Option<String>,
    pub estimated_calories: f64,
    #[serde(default)]
    pub items: Vec<LlmFoodItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FoodItemDoc {
    pub name: String,
    pub quantity: String,
    pub calories: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FoodEntryDoc {
    pub client_id: String,
    pub recorded_at: bson::DateTime,
    pub eaten_at: bson::DateTime,
    pub raw_transcript: String,
    pub summary: String,
    pub estimated_calories: f64,
    pub items: Vec<FoodItemDoc>,
    pub created_at: bson::DateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FoodParseResponse {
    pub client_id: String,
    pub raw_transcript: String,
    pub summary: String,
    pub eaten_at: DateTime<Utc>,
    pub estimated_calories: f64,
    pub items: Vec<FoodItemDoc>,
}

pub fn validate_food_proposal(
    client_id: Uuid,
    recorded_at: DateTime<Utc>,
    proposal: LlmFoodProposal,
    now: DateTime<Utc>,
) -> Result<(FoodEntryDoc, FoodParseResponse), AppError> {
    let raw_transcript = proposal.raw_transcript.trim().to_string();
    if raw_transcript.is_empty() {
        return Err(AppError::BadRequest(
            "raw_transcript must not be empty".into(),
        ));
    }

    let summary = proposal.summary.trim().to_string();
    if summary.is_empty() {
        return Err(AppError::BadRequest("summary must not be empty".into()));
    }

    let estimated_calories = clamp_calories(proposal.estimated_calories, MAX_ESTIMATED_CALORIES);

    let eaten_at = resolve_eaten_at(proposal.eaten_at.as_deref(), recorded_at);

    let items: Vec<FoodItemDoc> = proposal
        .items
        .into_iter()
        .filter_map(|item| {
            let name = item.name.trim().to_string();
            if name.is_empty() {
                return None;
            }
            let quantity = item.quantity.trim().to_string();
            Some(FoodItemDoc {
                name,
                quantity,
                calories: clamp_calories(item.calories, MAX_ITEM_CALORIES),
            })
        })
        .take(MAX_FOOD_ITEMS)
        .collect();

    let client_id_str = client_id.to_string();

    let doc = FoodEntryDoc {
        client_id: client_id_str.clone(),
        recorded_at: bson::DateTime::from_chrono(recorded_at),
        eaten_at: bson::DateTime::from_chrono(eaten_at),
        raw_transcript: raw_transcript.clone(),
        summary: summary.clone(),
        estimated_calories,
        items: items.clone(),
        created_at: bson::DateTime::from_chrono(now),
    };

    let response = FoodParseResponse {
        client_id: client_id_str,
        raw_transcript,
        summary,
        eaten_at,
        estimated_calories,
        items,
    };

    Ok((doc, response))
}

fn clamp_calories(value: f64, max: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    value.clamp(0.0, max)
}

fn resolve_eaten_at(proposed: Option<&str>, recorded_at: DateTime<Utc>) -> DateTime<Utc> {
    let Some(raw) = proposed.map(str::trim).filter(|s| !s.is_empty()) else {
        return recorded_at;
    };

    let Ok(parsed) = DateTime::parse_from_rfc3339(raw) else {
        return recorded_at;
    };

    let parsed_utc = parsed.with_timezone(&Utc);
    let window = Duration::hours(EATEN_AT_WINDOW_HOURS);
    let min_allowed = recorded_at - window;
    let max_allowed = recorded_at + window;

    if parsed_utc < min_allowed || parsed_utc > max_allowed {
        recorded_at
    } else {
        parsed_utc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_time() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-12-28T20:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn valid_proposal_is_trimmed_and_preserved() {
        let recorded_at = sample_time();
        let proposal = LlmFoodProposal {
            raw_transcript: "  two eggs and toast  ".into(),
            summary: " 2 eggs, 1 toast ".into(),
            eaten_at: Some("2026-12-28T19:30:00Z".into()),
            estimated_calories: 340.0,
            items: vec![
                LlmFoodItem {
                    name: " Eggs ".into(),
                    quantity: " 2 large ".into(),
                    calories: 180.0,
                },
                LlmFoodItem {
                    name: "Toast".into(),
                    quantity: "1 slice".into(),
                    calories: 160.0,
                },
            ],
        };

        let (doc, resp) =
            validate_food_proposal(Uuid::new_v4(), recorded_at, proposal, recorded_at).unwrap();

        assert_eq!(resp.raw_transcript, "two eggs and toast");
        assert_eq!(resp.summary, "2 eggs, 1 toast");
        assert_eq!(resp.estimated_calories, 340.0);
        assert_eq!(resp.eaten_at.to_rfc3339(), "2026-12-28T19:30:00+00:00");
        assert_eq!(doc.items.len(), 2);
        assert_eq!(doc.items[0].name, "Eggs");
        assert_eq!(doc.items[0].quantity, "2 large");
    }

    #[test]
    fn rejects_empty_summary_or_transcript() {
        let recorded_at = sample_time();
        let empty_summary = LlmFoodProposal {
            raw_transcript: "had an apple".into(),
            summary: "   ".into(),
            eaten_at: None,
            estimated_calories: 95.0,
            items: vec![],
        };
        assert!(matches!(
            validate_food_proposal(Uuid::new_v4(), recorded_at, empty_summary, recorded_at),
            Err(AppError::BadRequest(_))
        ));

        let empty_transcript = LlmFoodProposal {
            raw_transcript: " ".into(),
            summary: "1 apple".into(),
            eaten_at: None,
            estimated_calories: 95.0,
            items: vec![],
        };
        assert!(matches!(
            validate_food_proposal(Uuid::new_v4(), recorded_at, empty_transcript, recorded_at),
            Err(AppError::BadRequest(_))
        ));
    }

    #[test]
    fn clamps_calories_and_caps_items() {
        let recorded_at = sample_time();
        let items = (0..30)
            .map(|i| LlmFoodItem {
                name: format!("Item {i}"),
                quantity: "1".into(),
                calories: if i == 0 { -50.0 } else { 9999.0 },
            })
            .collect();

        let proposal = LlmFoodProposal {
            raw_transcript: "huge feast".into(),
            summary: "feast".into(),
            eaten_at: None,
            estimated_calories: 99999.0,
            items,
        };

        let (_, resp) =
            validate_food_proposal(Uuid::new_v4(), recorded_at, proposal, recorded_at).unwrap();

        assert_eq!(resp.estimated_calories, MAX_ESTIMATED_CALORIES);
        assert_eq!(resp.items.len(), MAX_FOOD_ITEMS);
        assert_eq!(resp.items[0].calories, 0.0);
        assert_eq!(resp.items[1].calories, MAX_ITEM_CALORIES);
    }

    #[test]
    fn out_of_bounds_or_invalid_eaten_at_falls_back_to_recorded_at() {
        let recorded_at = sample_time();

        for bad_ts in [
            None,
            Some("not-a-timestamp".into()),
            Some("2026-12-20T00:00:00Z".into()), // > 48h before
            Some("2027-01-05T00:00:00Z".into()), // > 48h after
        ] {
            let proposal = LlmFoodProposal {
                raw_transcript: "coffee".into(),
                summary: "black coffee".into(),
                eaten_at: bad_ts,
                estimated_calories: 5.0,
                items: vec![],
            };

            let (_, resp) =
                validate_food_proposal(Uuid::new_v4(), recorded_at, proposal, recorded_at).unwrap();
            assert_eq!(resp.eaten_at, recorded_at);
        }
    }
}
