use std::env;

#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub database_url: String,
    pub storage_dir: String,
    pub assets_dir: String,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let host = env::var("HANDWRITE_HOST").unwrap_or_else(|_| "0.0.0.0".into());
        let port = env::var("HANDWRITE_PORT")
            .unwrap_or_else(|_| "8080".into())
            .parse::<u16>()
            .map_err(|e| format!("HANDWRITE_PORT 非法：{e}"))?;
        let database_url = env::var("HANDWRITE_DATABASE_URL")
            .unwrap_or_else(|_| "sqlite://handwrite.db?mode=rwc".into());
        let storage_dir = env::var("HANDWRITE_STORAGE_DIR")
            .unwrap_or_else(|_| "data/storage".into());
        let assets_dir = env::var("HANDWRITE_ASSETS_DIR")
            .unwrap_or_else(|_| "web-assets".into());
        Ok(Self {
            host,
            port,
            database_url,
            storage_dir,
            assets_dir,
        })
    }
}
