//! Errors of the Quick Share protocol implementation.

use std::io;

#[derive(Debug, thiserror::Error)]
pub enum QuickShareError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),

    #[error("protocol error: {0}")]
    Protocol(String),

    #[error("handshake failed: {0}")]
    Handshake(String),

    #[error("the peer rejected the transfer: {0}")]
    Rejected(String),

    #[error("mDNS error: {0}")]
    Mdns(String),

    #[error("the transfer was cancelled")]
    Cancelled,
}

pub type Result<T> = std::result::Result<T, QuickShareError>;

impl QuickShareError {
    pub fn protocol(message: impl Into<String>) -> Self {
        Self::Protocol(message.into())
    }

    pub fn handshake(message: impl Into<String>) -> Self {
        Self::Handshake(message.into())
    }
}
