//! Google Quick Share (formerly Nearby Share) over the local network.
//!
//! This is the Wi-Fi LAN transport Android, Windows and ChromeOS use to
//! discover each other: mDNS `_FC9F5ED42C8A._tcp` for discovery, a plain TCP
//! connection with a UKEY2 handshake and SecureMessage encryption, then the
//! Nearby Connections framing that carries files and text.
//!
//! A receiver advertises itself and listens, a sender browses and connects.
//! The protocol is not authenticated: both devices show the same 4-digit PIN
//! derived from the handshake, and the user confirms the transfer on the
//! receiving side. This module exposes that confirmation as
//! [`ServerEvent::Introduction`] with a oneshot the application answers.
//!
//! Implemented from the canonical protos of `google/nearby` and
//! `google/ukey2` (Apache-2.0) and the NearDrop reference implementation
//! (Unlicense). The protocol is a Google specification, not a LocalSend one:
//! it needs its own discovery, server and client, which is why none of the
//! LocalSend HTTP code is reused.
//!
//! ```no_run
//! # use localsend::quickshare::{QuickShareServer, ServerConfig, ServerEvent, Decision};
//! # use std::path::PathBuf;
//! # async fn run() -> anyhow::Result<()> {
//! let (event_tx, mut event_rx) = tokio::sync::mpsc::channel(16);
//! let server = QuickShareServer::start(ServerConfig {
//!     alias: "Laptop".into(),
//!     device_type: localsend::quickshare::proto::consts::DEVICE_LAPTOP,
//!     port: 0,
//!     save_dir: PathBuf::from("/tmp/incoming"),
//!     event_tx,
//! })
//! .await?;
//!
//! tokio::spawn(async move {
//!     while let Some(event) = event_rx.recv().await {
//!         if let ServerEvent::Introduction { respond, .. } = event {
//!             let _ = respond.send(Decision::Accept);
//!         }
//!     }
//! });
//! # Ok(())
//! # }
//! ```

pub mod client;
pub mod connection;
pub mod crypto;
pub mod discovery;
pub mod endpoint;
pub mod error;
pub mod frame;
pub mod proto;
pub mod server;

pub use client::{send, SendConfig, SendEvent, SendItem};
pub use discovery::{DiscoveryConfig, DiscoveryEvent, QuickShareDiscovery};
pub use endpoint::{random_endpoint_id, EndpointId, QuickShareDevice};
pub use error::{QuickShareError, Result};
pub use server::{
    Decision, IncomingFile, QuickShareServer, ReceivedFile, ServerConfig, ServerEvent,
};
