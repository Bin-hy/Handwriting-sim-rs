mod config;
mod error;
mod middleware;
mod routes;
mod services;

use std::path::PathBuf;

use axum::{
    middleware as axum_middleware,
    routing::{get, post},
    Router,
};
use config::Config;
use services::db::Db;
use services::storage::Storage;
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

#[derive(Clone)]
struct AppState {
    db: Db,
    storage: Storage,
    assets_dir: PathBuf,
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
    let storage = Storage::init_fs(std::path::Path::new(&cfg.storage_dir))?;
    tracing::info!(database = %cfg.database_url, storage = %cfg.storage_dir, "存储已就绪");
    let state = AppState {
        db,
        storage,
        assets_dir: PathBuf::from(&cfg.assets_dir),
    };

    let app = Router::new()
        .route("/healthz", get(routes::health::health))
        .route("/api/session", post(routes::session::session))
        .route("/api/assets/manifest", get(routes::assets::manifest))
        .nest_service("/assets", ServeDir::new(&cfg.assets_dir))
        .with_state(state)
        .layer(axum_middleware::from_fn(middleware::context::context))
        .layer(TraceLayer::new_for_http());

    let addr = format!("{}:{}", cfg.host, cfg.port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!(addr, "handwrite-server 启动");
    axum::serve(listener, app).await?;
    Ok(())
}
