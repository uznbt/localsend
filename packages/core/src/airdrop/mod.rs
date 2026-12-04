//! AirDrop over AWDL.
//!
//! AirDrop does not run over TCP/IP on the normal Wi-Fi interface. iPhones and
//! Macs announce themselves with AWDL, a peer-to-peer link layer that Apple
//! implements on top of raw 802.11 frames, and only then do the usual mDNS and
//! HTTPS transfers happen over an AWDL "interface". Reaching an iPhone
//! therefore means implementing both layers:
//!
//! * [`awdl`] — the link layer: action frames, master election, synchronisation
//!   and the raw monitor-mode transport.
//! * The application layer (mDNS, `/Discover`, `/Ask`, `/Upload`, CPIO) is not
//!   implemented yet.
//!
//! This module is behind the `airdrop` Cargo feature and does not touch the
//! LocalSend v2 protocol.

pub mod awdl;
pub mod client;
pub mod cpio;
pub mod dvzip;
pub mod error;
pub mod protocol;
pub mod server;
pub(crate) mod temp;
pub mod tls;
