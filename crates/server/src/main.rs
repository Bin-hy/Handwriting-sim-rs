mod config;
mod routes;
mod services;

use axum::{routing::get, Router};
use config::Config;
use services::db::Db;
use tower_http::trace::TraceLayer;

#[derive(Clone)]
struct AppState {
    db: Db,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,tower_http=info".into()),
        )
        .init();

    let cfg = Config::from_env()?;
    let db = Db::init(&cfg.database_url).await?;
    tracing::info!(database = %cfg.database_url, "数据库已就绪");
    let state = AppState { db };

    let app = Router::new()
        .route("/healthz", get(routes::health::health))
        .with_state(state)
        .layer(TraceLayer::new_for_http());

    let addr = format!("{}:{}", cfg.host, cfg.port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!(addr, "handwrite-server 启动");
    axum::serve(listener, app).await?;
    Ok(())
}
