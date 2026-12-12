use thiserror::Error;

#[derive(Debug, Error)]
pub enum CraftError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Configuration error: {0}")]
    Config(String),

    #[error("Storage error: {0}")]
    Storage(String),

    #[error("Scan cancelled")]
    ScanCancelled,

    #[error("Cleanup safety violation: {0}")]
    SafetyViolation(String),

    #[error("Platform operation unsupported: {0}")]
    Unsupported(String),
}

pub type CraftResult<T> = Result<T, CraftError>;
