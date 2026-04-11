use std::env;
use std::fmt;

use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    All,
    Aggregator,
    Server,
}

impl Mode {
    pub fn from_env() -> Self {
        match env::var("TREMOLO_MODE").as_deref() {
            Ok("all") | Err(_) => Self::All,
            Ok("aggregator") => Self::Aggregator,
            Ok("server") => Self::Server,
            Ok(other) => {
                tracing::warn!(value = other, "unrecognized TREMOLO_MODE, defaulting to all");
                Self::All
            }
        }
    }
}

#[derive(Clone)]
pub struct TremoloConfig {
    pub database_url: String,
    pub mode: Mode,
    pub mpp_secret_key: Option<String>,
    pub recipient: Option<String>,
}

impl fmt::Debug for TremoloConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TremoloConfig")
            .field("database_url", &"[REDACTED]")
            .field("mode", &self.mode)
            .field("mpp_secret_key", &self.mpp_secret_key.as_ref().map(|_| "[REDACTED]"))
            .field("recipient", &self.recipient)
            .finish()
    }
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("missing required environment variable: {var}")]
    MissingVar { var: &'static str },
}

impl TremoloConfig {
    pub fn from_env() -> Result<Self, ConfigError> {
        let database_url = env::var("TREMOLO_DATABASE_URL")
            .or_else(|_| env::var("DATABASE_URL"))
            .map_err(|_| ConfigError::MissingVar { var: "TREMOLO_DATABASE_URL" })?;

        Ok(Self {
            database_url,
            mode: Mode::from_env(),
            mpp_secret_key: env::var("MPP_SECRET_KEY").ok().filter(|s| !s.is_empty()),
            recipient: env::var("TREMOLO_RECIPIENT").ok().filter(|s| !s.is_empty()),
        })
    }
}
