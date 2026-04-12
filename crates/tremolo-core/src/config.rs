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

impl fmt::Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::All => write!(f, "all"),
            Self::Aggregator => write!(f, "aggregator"),
            Self::Server => write!(f, "server"),
        }
    }
}

#[derive(Clone)]
pub struct TremoloConfig {
    pub database_url: String,
    pub mode: Mode,
    pub mpp_secret_key: Option<String>,
    pub recipient: Option<String>,
    pub listen_addr: String,
    pub rpc_url: String,
    pub escrow_address: String,
    pub chain_id: u64,
}

impl fmt::Debug for TremoloConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TremoloConfig")
            .field("database_url", &"[REDACTED]")
            .field("mode", &self.mode)
            .field("mpp_secret_key", &self.mpp_secret_key.as_ref().map(|_| "[REDACTED]"))
            .field("recipient", &self.recipient)
            .field("listen_addr", &self.listen_addr)
            .field("rpc_url", &self.rpc_url)
            .field("escrow_address", &self.escrow_address)
            .field("chain_id", &self.chain_id)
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

        let listen_addr = env::var("TREMOLO_ADDR").unwrap_or_else(|_| "0.0.0.0:3000".to_string());
        let rpc_url = env::var("TREMOLO_RPC_URL")
            .unwrap_or_else(|_| "https://rpc.moderato.tempo.xyz".to_string());
        let escrow_address = env::var("TREMOLO_ESCROW_ADDRESS")
            .unwrap_or_else(|_| "0xe1c4d3dce17bc111181ddf716f75bae49e61a336".to_string());
        let chain_id =
            env::var("TREMOLO_CHAIN_ID").ok().and_then(|s| s.parse().ok()).unwrap_or(42431);

        Ok(Self {
            database_url,
            mode: Mode::from_env(),
            mpp_secret_key: env::var("MPP_SECRET_KEY").ok().filter(|s| !s.is_empty()),
            recipient: env::var("TREMOLO_RECIPIENT").ok().filter(|s| !s.is_empty()),
            listen_addr,
            rpc_url,
            escrow_address,
            chain_id,
        })
    }
}
