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

/// Endpoint pricing configuration.
///
/// Charge endpoints (search, article) use pathUSD strings passed to MPP's
/// `charge()` which converts internally. The headline stream uses base units
/// (6 decimals) for the metering layer. See README for details.
#[derive(Clone, Debug)]
pub struct Pricing {
    /// Search query charge in pathUSD (default: "0.001").
    pub search_charge: String,
    /// Article detail charge in pathUSD (default: "0.005").
    pub article_charge: String,
    /// Cost per headline in base units, 6 decimals (default: 100 = $0.0001).
    pub headline_tick_cost: u128,
    /// String representation of `headline_tick_cost` for MPP headers.
    pub headline_tick_cost_str: String,
}

impl Default for Pricing {
    fn default() -> Self {
        Self {
            search_charge: "0.001".to_string(),
            article_charge: "0.005".to_string(),
            headline_tick_cost: 100,
            headline_tick_cost_str: "100".to_string(),
        }
    }
}

impl Pricing {
    pub fn from_env() -> Self {
        let search_charge =
            env::var("TREMOLO_PRICE_SEARCH").unwrap_or_else(|_| "0.001".to_string());
        let article_charge =
            env::var("TREMOLO_PRICE_ARTICLE").unwrap_or_else(|_| "0.005".to_string());
        let headline_tick_cost: u128 = match env::var("TREMOLO_PRICE_HEADLINE").ok() {
            Some(s) if s.contains('.') => {
                tracing::error!(
                    value = %s,
                    "TREMOLO_PRICE_HEADLINE must be an integer (base units, 6 decimals), not a decimal. \
                     Example: 100 = $0.0001, 1000 = $0.001. Using default 100."
                );
                100
            }
            Some(s) => s.parse().unwrap_or_else(|_| {
                tracing::error!(value = %s, "invalid TREMOLO_PRICE_HEADLINE, using default 100");
                100
            }),
            None => 100,
        };
        let headline_tick_cost_str = headline_tick_cost.to_string();

        Self { search_charge, article_charge, headline_tick_cost, headline_tick_cost_str }
    }
}

#[derive(Clone)]
pub struct TremoloConfig {
    pub database_url: String,
    pub mode: Mode,
    pub paid: bool,
    pub secret_key: Option<String>,
    pub recipient: Option<String>,
    pub fee_payer: bool,
    pub demo: bool,
    pub listen_addr: String,
    pub internal_addr: String,
    pub rpc_url: String,
    pub escrow_address: String,
    pub chain_id: u64,
    pub pricing: Pricing,
}

impl fmt::Debug for TremoloConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TremoloConfig")
            .field("database_url", &"[REDACTED]")
            .field("mode", &self.mode)
            .field("paid", &self.paid)
            .field("secret_key", &self.secret_key.as_ref().map(|_| "[REDACTED]"))
            .field("recipient", &self.recipient)
            .field("fee_payer", &self.fee_payer)
            .field("demo", &self.demo)
            .field("listen_addr", &self.listen_addr)
            .field("internal_addr", &self.internal_addr)
            .field("rpc_url", &self.rpc_url)
            .field("escrow_address", &self.escrow_address)
            .field("chain_id", &self.chain_id)
            .field("pricing", &self.pricing)
            .finish()
    }
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("missing required environment variable: {var}")]
    MissingVar { var: &'static str },
    #[error("{msg}")]
    Invalid { msg: String },
}

impl TremoloConfig {
    pub fn from_env() -> Result<Self, ConfigError> {
        let database_url = env::var("TREMOLO_DATABASE_URL")
            .or_else(|_| env::var("DATABASE_URL"))
            .map_err(|_| ConfigError::MissingVar { var: "TREMOLO_DATABASE_URL" })?;

        let listen_addr = env::var("TREMOLO_ADDR").unwrap_or_else(|_| "0.0.0.0:3000".to_string());
        let internal_addr =
            env::var("TREMOLO_INTERNAL_ADDR").unwrap_or_else(|_| "0.0.0.0:9090".to_string());
        let rpc_url = env::var("TREMOLO_RPC_URL")
            .unwrap_or_else(|_| "https://rpc.moderato.tempo.xyz".to_string());
        let escrow_address = env::var("TREMOLO_ESCROW_ADDRESS")
            .unwrap_or_else(|_| "0xe1c4d3dce17bc111181ddf716f75bae49e61a336".to_string());
        let chain_id =
            env::var("TREMOLO_CHAIN_ID").ok().and_then(|s| s.parse().ok()).unwrap_or(42431);

        let paid = env::var("TREMOLO_PAID").as_deref() == Ok("true");
        let recipient = env::var("TREMOLO_RECIPIENT").ok().filter(|s| !s.is_empty());
        let fee_payer = env::var("TREMOLO_FEE_PAYER").as_deref() == Ok("true");
        let demo = env::var("TREMOLO_DEMO").as_deref() == Ok("true");

        let secret_key = env::var("TREMOLO_SECRET_KEY").ok().filter(|s| !s.is_empty());

        if paid && recipient.is_none() {
            return Err(ConfigError::Invalid {
                msg: "TREMOLO_PAID=true requires TREMOLO_RECIPIENT to be set".to_string(),
            });
        }

        if paid && secret_key.is_none() {
            return Err(ConfigError::Invalid {
                msg: "TREMOLO_PAID=true requires TREMOLO_SECRET_KEY to be set (used to sign payment challenges)".to_string(),
            });
        }

        if fee_payer && !paid {
            return Err(ConfigError::Invalid {
                msg: "TREMOLO_FEE_PAYER=true requires TREMOLO_PAID=true".to_string(),
            });
        }

        Ok(Self {
            database_url,
            mode: Mode::from_env(),
            paid,
            secret_key,
            recipient,
            fee_payer,
            demo,
            listen_addr,
            internal_addr,
            rpc_url,
            escrow_address,
            chain_id,
            pricing: Pricing::from_env(),
        })
    }
}
