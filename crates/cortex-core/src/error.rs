use thiserror::Error;

#[derive(Debug, Error)]
pub enum CortexError {
    #[error("Database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("YAML error: {0}")]
    Yaml(#[from] serde_yaml::Error),

    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("Node not found: {0}")]
    NodeNotFound(String),

    #[error("Session not found: {0}")]
    SessionNotFound(String),

    #[error("Vault safety violation: {0}")]
    VaultSafetyViolation(String),

    #[error("Privacy firewall blocked: {0}")]
    PrivacyBlocked(String),

    #[error("Budget cap exceeded: spent ${spent:.2} / cap ${cap:.2}")]
    BudgetExceeded { spent: f64, cap: f64 },

    #[error("Invalid input: {0}")]
    InvalidInput(String),

    #[error("Internal error: {0}")]
    Internal(String),
}

pub type CortexResult<T> = Result<T, CortexError>;
