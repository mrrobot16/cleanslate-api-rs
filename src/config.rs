use std::env;
use std::net::SocketAddr;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("missing required environment variable: {0}")]
    MissingVar(&'static str),
    #[error("invalid value for environment variable {0}: {1}")]
    InvalidVar(&'static str, String),
}

#[derive(Debug, Clone)]
pub struct Config {
    pub port: u16,
    pub watch_api_token: String,
    pub mongodb_uri: String,
    pub mongodb_db_name: String,
    pub llm_api_key: String,
    pub llm_api_base_url: String,
    pub llm_model: String,
    pub max_audio_bytes: usize,
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let _ = dotenvy::dotenv();

        let port = match env::var("PORT") {
            Ok(val) => val
                .parse::<u16>()
                .map_err(|_| ConfigError::InvalidVar("PORT", val))?,
            Err(_) => 8080,
        };

        let watch_api_token = required_non_empty("WATCH_API_TOKEN")?;
        let mongodb_uri = required_non_empty("MONGODB_URI")?;
        let mongodb_db_name = env::var("MONGODB_DB_NAME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "cleanslate-db".to_string());

        let llm_api_key = required_non_empty("LLM_API_KEY")?;
        let llm_api_base_url = env::var("LLM_API_BASE_URL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "https://generativelanguage.googleapis.com".to_string());
        let llm_model = env::var("LLM_MODEL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "gemini-2.5-flash".to_string());

        let max_audio_bytes = match env::var("MAX_AUDIO_BYTES") {
            Ok(val) => val
                .parse::<usize>()
                .map_err(|_| ConfigError::InvalidVar("MAX_AUDIO_BYTES", val))?,
            Err(_) => 5 * 1024 * 1024,
        };

        Ok(Self {
            port,
            watch_api_token,
            mongodb_uri,
            mongodb_db_name,
            llm_api_key,
            llm_api_base_url,
            llm_model,
            max_audio_bytes,
        })
    }

    pub fn bind_addr(&self) -> SocketAddr {
        SocketAddr::from(([0, 0, 0, 0], self.port))
    }
}

fn required_non_empty(name: &'static str) -> Result<String, ConfigError> {
    let val = env::var(name).map_err(|_| ConfigError::MissingVar(name))?;
    let trimmed = val.trim().to_string();
    if trimmed.is_empty() {
        return Err(ConfigError::InvalidVar(name, "must not be empty".into()));
    }
    Ok(trimmed)
}
