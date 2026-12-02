use std::env;

#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let host = env::var("HANDWRITE_HOST").unwrap_or_else(|_| "0.0.0.0".into());
        let port = env::var("HANDWRITE_PORT")
            .unwrap_or_else(|_| "8080".into())
            .parse::<u16>()
            .map_err(|e| format!("HANDWRITE_PORT 非法：{e}"))?;
        Ok(Self { host, port })
    }
}
