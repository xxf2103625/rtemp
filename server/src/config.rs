#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub jwt_secret: String,
    pub jwt_expires_secs: i64,
    pub cors_origins: Vec<String>,
    pub static_dir: String,
}

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

impl Config {
    pub fn from_env() -> Self {
        let cors_origins = env_or("RTP_CORS_ORIGINS", "http://localhost:5173")
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        Self {
            host: env_or("RTP_HOST", "0.0.0.0"),
            port: env_or("RTP_PORT", "8080").parse().expect("RTP_PORT invalid"),
            jwt_secret: env_or("RTP_JWT_SECRET", "rtemp-dev-secret-change-me"),
            jwt_expires_secs: env_or("RTP_JWT_EXPIRES_SECS", "86400")
                .parse()
                .expect("RTP_JWT_EXPIRES_SECS invalid"),
            cors_origins,
            static_dir: env_or("RTP_STATIC_DIR", "../web/dist"),
        }
    }
}
