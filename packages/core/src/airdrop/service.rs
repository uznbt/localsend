//! One AirDrop node: the AWDL runtime, the HTTPS receiver and mDNS.
//!
//! The link layer and the application layer have different execution models.
//! [`awdl::Runtime`] owns the radio with a blocking `poll(2)` loop and has to
//! stay on one thread; the receiver and the discovery daemon are asynchronous.
//! A node therefore puts the runtime on its own thread and runs everything
//! else on the caller's Tokio runtime.
//!
//! The receiver binds the AWDL link-local address, so a sender that resolved
//! this node through mDNS reaches it over the TUN device and the radio.

use crate::airdrop::awdl::{Runtime, RuntimeConfig};
use crate::airdrop::discovery::{Discovery, DiscoveryConfig, DiscoveryEvent, Peer};
use crate::airdrop::error::Result;
use crate::airdrop::protocol;
use crate::airdrop::server::{AskHandler, Server, ServerConfig};
use crate::airdrop::tls::Identity;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr, SocketAddr, SocketAddrV6};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// Everything a node needs to run.
pub struct NodeConfig {
    /// The radio and TUN setup.
    pub runtime: RuntimeConfig,
    /// Where accepted files are written.
    pub destination: PathBuf,
    /// The name senders see in `/Discover` and mDNS.
    pub computer_name: String,
    /// The model senders see in `/Discover`.
    pub model_name: String,
    /// The largest accepted upload and decompressed archive.
    pub max_upload_bytes: u64,
    /// How long an accepted `/Ask` waits for its `/Upload`.
    pub transfer_timeout: Duration,
    /// Consent hook; `None` accepts every transfer.
    pub on_ask: Option<AskHandler>,
    /// Publish `_airdrop._tcp` and browse for other nodes.
    pub advertise: bool,
}

impl NodeConfig {
    pub fn new(
        runtime: RuntimeConfig,
        destination: impl Into<PathBuf>,
        computer_name: impl Into<String>,
    ) -> Self {
        let computer_name = computer_name.into();
        Self {
            runtime,
            destination: destination.into(),
            model_name: "Linux".to_string(),
            computer_name,
            max_upload_bytes: 16 * 1024 * 1024 * 1024,
            transfer_timeout: Duration::from_secs(120),
            on_ask: None,
            advertise: true,
        }
    }
}

/// A running node. Dropping it stops everything it started.
pub struct Node {
    local_addr: SocketAddr,
    link_local: Ipv6Addr,
    ifindex: u32,
    server: Option<Server>,
    stop: Arc<AtomicBool>,
    runtime: Option<std::thread::JoinHandle<()>>,
    discovery: Option<tokio::task::JoinHandle<()>>,
    peers: Arc<Mutex<HashMap<String, Peer>>>,
    cancel: CancellationToken,
}

impl Node {
    pub async fn start(config: NodeConfig) -> Result<Self> {
        let runtime = Runtime::start(config.runtime.clone())?;
        let link_local = runtime.link_local();
        let ifindex = runtime.ifindex()?;
        let local_addr = SocketAddr::V6(SocketAddrV6::new(link_local, protocol::PORT, 0, ifindex));

        let identity = Identity::generate(&config.computer_name)?;
        let mut server_config = ServerConfig::new(local_addr, &config.destination, identity);
        server_config.computer_name = config.computer_name.clone();
        server_config.model_name = config.model_name.clone();
        server_config.max_upload_bytes = config.max_upload_bytes;
        server_config.transfer_timeout = config.transfer_timeout;
        server_config.on_ask = config.on_ask.clone();
        let server = Server::start(server_config).await?;

        let peers = Arc::new(Mutex::new(HashMap::new()));
        let cancel = CancellationToken::new();
        let discovery = if config.advertise {
            let discovery_config = DiscoveryConfig::new(
                config.runtime.tun.clone(),
                format!("{}.{}", config.computer_name, std::process::id()),
                IpAddr::V6(link_local),
            );
            let discovery = Discovery::start(discovery_config)?;
            Some(spawn_discovery(discovery, peers.clone(), cancel.clone()))
        } else {
            None
        };

        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let thread = std::thread::Builder::new()
            .name("awdl".to_string())
            .spawn(move || match runtime.run(&thread_stop) {
                Ok(stats) => tracing::info!(
                    "airdrop: AWDL stopped after {} action and {} data frames",
                    stats.tx_actions,
                    stats.tx_data
                ),
                Err(error) => tracing::error!("airdrop: AWDL runtime failed: {error}"),
            })?;

        Ok(Self {
            local_addr,
            link_local,
            ifindex,
            server: Some(server),
            stop,
            runtime: Some(thread),
            discovery,
            peers,
            cancel,
        })
    }

    /// The HTTPS address on the AWDL interface, including its scope ID.
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn link_local(&self) -> Ipv6Addr {
        self.link_local
    }

    /// The interface index of the TUN device, for scoping peer addresses.
    pub fn ifindex(&self) -> u32 {
        self.ifindex
    }

    /// Receivers currently advertised on the AWDL link, excluding this node.
    pub fn peers(&self) -> Vec<Peer> {
        let peers = self.peers.lock().unwrap_or_else(|error| error.into_inner());
        peers.values().cloned().collect()
    }

    /// Stops the receiver, the advertisement and the radio, in that order.
    pub async fn shutdown(mut self) {
        self.cancel.cancel();
        if let Some(discovery) = self.discovery.take() {
            let _ = discovery.await;
        }
        if let Some(server) = self.server.take() {
            server.shutdown().await;
        }
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.runtime.take() {
            let _ = tokio::task::spawn_blocking(move || thread.join()).await;
        }
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.stop.store(true, Ordering::Relaxed);
        if let Some(discovery) = self.discovery.take() {
            discovery.abort();
        }
        if let Some(server) = self.server.take() {
            // `Server` stops its accept loop when dropped.
            drop(server);
        }
        if let Some(thread) = self.runtime.take() {
            let _ = thread.join();
        }
    }
}

fn spawn_discovery(
    mut discovery: Discovery,
    peers: Arc<Mutex<HashMap<String, Peer>>>,
    cancel: CancellationToken,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let event = tokio::select! {
                _ = cancel.cancelled() => break,
                event = discovery.next() => event,
            };
            let Some(event) = event else {
                break;
            };
            let mut map = peers.lock().unwrap_or_else(|error| error.into_inner());
            match event {
                DiscoveryEvent::Resolved(peer) => {
                    map.insert(peer.full_name.clone(), peer);
                }
                DiscoveryEvent::Removed { full_name } => {
                    map.remove(&full_name);
                }
            }
        }
        discovery.stop().await;
    })
}
