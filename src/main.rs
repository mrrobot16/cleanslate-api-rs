use std::sync::Arc;
use std::time::Instant;

use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;
use watch_tracker_api::auth::AuthToken;
use watch_tracker_api::config::Config;
use watch_tracker_api::repo::mongo::MongoTrackerRepo;
use watch_tracker_api::routes::{AppState, build_router};
use watch_tracker_api::services::llm::GeminiLlmClient;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,watch_tracker_api=debug")),
        )
        .init();

    let config = Config::from_env()?;
    let addr = config.bind_addr();

    let repo = MongoTrackerRepo::connect(&config.mongodb_uri, &config.mongodb_db_name).await?;
    if let Err(e) = repo.ensure_indexes().await {
        tracing::warn!("failed to ensure MongoDB indexes on startup: {e}");
    }

    let llm = GeminiLlmClient::new(
        config.llm_api_key.clone(),
        config.llm_api_base_url.clone(),
        config.llm_model.clone(),
    );

    let state = AppState {
        repo: Arc::new(repo),
        llm: Arc::new(llm),
        auth_token: AuthToken::new(config.watch_api_token.clone()),
        max_audio_bytes: config.max_audio_bytes,
        started_at: Instant::now(),
    };

    let app = build_router(state);
    let listener = TcpListener::bind(addr).await?;
    tracing::info!("listening on {}", addr);

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("shutdown signal received, draining connections");
}
