//! Errors of the AirDrop/AWDL stack.

use thiserror::Error;

pub type Result<T> = std::result::Result<T, AirdropError>;

#[derive(Debug, Error)]
pub enum AirdropError {
    #[error("truncated {what}: need {need} bytes, have {have}")]
    Truncated {
        what: &'static str,
        need: usize,
        have: usize,
    },
    #[error("malformed {what}: {reason}")]
    Malformed {
        what: &'static str,
        reason: &'static str,
    },
    #[error("unsupported {what}: {value}")]
    Unsupported { what: &'static str, value: String },
    #[error("{what} exceeds the {limit}-byte limit")]
    TooLarge { what: &'static str, limit: u64 },
    #[error(transparent)]
    Io(#[from] std::io::Error),
}
