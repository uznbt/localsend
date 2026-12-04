//! mDNS advertisement and browsing for AirDrop.
//!
//! Receivers publish `_airdrop._tcp` with a `flags` TXT record. The flags are
//! a capability bitmask; a sender only talks to a receiver that supports
//! pipelining or mixed types. The name a sender shows comes from `/Discover`,
//! not from the mDNS instance, so the instance label only has to be unique.
//!
//! The daemon is restricted to the AWDL interface: publishing AirDrop on the
//! uplink would advertise a service nobody can reach there.

use crate::airdrop::error::{AirdropError, Result};
use crate::airdrop::protocol::{self, flags};
use mdns_sd::{IfKind, ResolvedService, ServiceDaemon, ServiceEvent, ServiceInfo};
use std::net::{IpAddr, SocketAddr, SocketAddrV4, SocketAddrV6};
use tokio::sync::mpsc;

/// Everything needed to publish one receiver.
pub struct DiscoveryConfig {
    /// The interface mDNS runs on, normally `awdl0`.
    pub interface: String,
    /// The mDNS instance label. Must be unique on the link.
    pub instance_name: String,
    /// The SRV target, for example `linux.local.`.
    pub host_name: String,
    /// The address senders should connect to.
    pub address: IpAddr,
    /// The HTTPS port, normally [`protocol::PORT`].
    pub port: u16,
    /// The capability bits advertised in the TXT record.
    pub flags: u32,
    /// Register the service. A sender that only browses turns this off.
    pub advertise: bool,
    /// Browse for other receivers.
    pub browse: bool,
}

impl DiscoveryConfig {
    pub fn new(
        interface: impl Into<String>,
        instance_name: impl Into<String>,
        address: IpAddr,
    ) -> Self {
        let instance_name = instance_name.into();
        Self {
            host_name: format!("{instance_name}.local."),
            interface: interface.into(),
            instance_name,
            address,
            port: protocol::PORT,
            flags: flags::DEFAULT,
            advertise: true,
            browse: true,
        }
    }
}

/// A receiver found on the AWDL link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peer {
    pub full_name: String,
    pub host_name: String,
    pub addresses: Vec<IpAddr>,
    pub port: u16,
    pub flags: u32,
}

impl Peer {
    /// Whether sharingd would keep this receiver in its browser list.
    pub fn is_viable(&self) -> bool {
        self.flags & flags::MINIMUM_VIABLE != 0
    }

    /// The address to connect to. AWDL is IPv6 link-local, which only works
    /// with the scope ID of the TUN interface; a global address is returned
    /// unchanged.
    pub fn socket_addr(&self, scope_id: u32) -> Option<SocketAddr> {
        let link_local = |ip: &IpAddr| match ip {
            IpAddr::V6(v6) => (v6.segments()[0] & 0xffc0) == 0xfe80,
            IpAddr::V4(_) => false,
        };
        let ip = self
            .addresses
            .iter()
            .find(|ip| link_local(ip))
            .or_else(|| self.addresses.iter().find(|ip| ip.is_ipv6()))
            .or_else(|| self.addresses.first())?;
        Some(match ip {
            IpAddr::V6(v6) => {
                let scope = if link_local(ip) { scope_id } else { 0 };
                SocketAddr::V6(SocketAddrV6::new(*v6, self.port, 0, scope))
            }
            IpAddr::V4(v4) => SocketAddr::V4(SocketAddrV4::new(*v4, self.port)),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscoveryEvent {
    Resolved(Peer),
    Removed { full_name: String },
}

/// A running advertisement and browse.
pub struct Discovery {
    daemon: ServiceDaemon,
    full_name: String,
    browse: bool,
    events: mpsc::Receiver<DiscoveryEvent>,
}

impl Discovery {
    pub fn start(config: DiscoveryConfig) -> Result<Self> {
        let daemon = ServiceDaemon::new().map_err(discovery_error)?;
        // mdns-sd filters interfaces whose name starts with `awdl` as Apple
        // peer-to-peer by default; that is exactly the interface we want.
        daemon.include_apple_p2p(true).map_err(discovery_error)?;
        // The default selection is "all interfaces"; turn that off first so
        // only the AWDL interface keeps its sockets.
        daemon
            .disable_interface(IfKind::All)
            .map_err(discovery_error)?;
        daemon
            .enable_interface(config.interface.as_str())
            .map_err(discovery_error)?;

        let properties = [("flags", config.flags.to_string())];
        let full_name = if config.advertise {
            let info = ServiceInfo::new(
                protocol::SERVICE_TYPE,
                &config.instance_name,
                &config.host_name,
                config.address,
                config.port,
                &properties[..],
            )
            .map_err(discovery_error)?;
            let full_name = info.get_fullname().to_string();
            daemon.register(info).map_err(discovery_error)?;
            full_name
        } else {
            String::new()
        };

        let (tx, events) = mpsc::channel(64);
        if config.browse {
            let receiver = daemon
                .browse(protocol::SERVICE_TYPE)
                .map_err(discovery_error)?;
            let own_name = full_name.clone();
            tokio::spawn(async move {
                while let Ok(event) = receiver.recv_async().await {
                    let event = match event {
                        ServiceEvent::ServiceResolved(info) => {
                            if info.get_fullname() == own_name {
                                continue;
                            }
                            Some(DiscoveryEvent::Resolved(peer_from_info(&info)))
                        }
                        ServiceEvent::ServiceRemoved(_, full_name) => {
                            Some(DiscoveryEvent::Removed { full_name })
                        }
                        _ => None,
                    };
                    if let Some(event) = event {
                        if tx.send(event).await.is_err() {
                            return;
                        }
                    }
                }
            });
        }

        Ok(Self {
            daemon,
            full_name,
            browse: config.browse,
            events,
        })
    }

    /// Waits for the next advertisement or removal.
    pub async fn next(&mut self) -> Option<DiscoveryEvent> {
        self.events.recv().await
    }

    /// Withdraws the advertisement and stops the daemon.
    pub async fn stop(self) {
        if !self.full_name.is_empty() {
            if let Ok(status) = self.daemon.unregister(&self.full_name) {
                let _ = status.recv_async().await;
            }
        }
        if self.browse {
            let _ = self.daemon.stop_browse(protocol::SERVICE_TYPE);
        }
        if let Ok(status) = self.daemon.shutdown() {
            let _ = status.recv_async().await;
        }
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        // `stop` is the clean path; this at least makes the daemon exit when
        // the owner is dropped without calling it.
        let _ = self.daemon.shutdown();
    }
}

fn peer_from_info(info: &ResolvedService) -> Peer {
    peer_from_parts(
        info.get_fullname().to_string(),
        info.get_hostname().to_string(),
        info.get_port(),
        info.get_addresses()
            .iter()
            .map(|address| address.to_ip_addr()),
        info.get_property_val_str("flags"),
    )
}

fn peer_from_parts(
    full_name: String,
    host_name: String,
    port: u16,
    addresses: impl Iterator<Item = IpAddr>,
    flags: Option<&str>,
) -> Peer {
    Peer {
        full_name,
        host_name,
        addresses: addresses.collect(),
        port,
        flags: flags.and_then(|value| value.parse().ok()).unwrap_or(0),
    }
}

fn discovery_error(error: impl std::fmt::Display) -> AirdropError {
    AirdropError::Discovery(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(flags: Option<&str>) -> Peer {
        peer_from_parts(
            "Test receiver._airdrop._tcp.local.".to_string(),
            "test.local.".to_string(),
            8771,
            std::iter::once("fe80::1234".parse().unwrap()),
            flags,
        )
    }

    #[test]
    fn a_receiver_is_parsed_from_its_advertisement() {
        let peer = peer(Some("137"));
        assert_eq!(peer.port, 8771);
        assert_eq!(peer.flags, flags::DEFAULT);
        assert!(peer.is_viable());
        assert!(peer.addresses.contains(&"fe80::1234".parse().unwrap()));
    }

    #[test]
    fn a_receiver_without_capabilities_is_not_viable() {
        assert!(!peer(Some("1")).is_viable());
    }

    #[test]
    fn a_link_local_peer_keeps_the_scope() {
        let peer = peer(Some("137"));
        assert_eq!(
            peer.socket_addr(13).unwrap(),
            "[fe80::1234%13]:8771".parse().unwrap()
        );
    }

    #[test]
    fn a_global_peer_is_not_scoped() {
        let peer = peer_from_parts(
            "Test receiver._airdrop._tcp.local.".to_string(),
            "test.local.".to_string(),
            8771,
            std::iter::once("2001:db8::1".parse().unwrap()),
            Some("137"),
        );
        assert_eq!(
            peer.socket_addr(13).unwrap(),
            "[2001:db8::1]:8771".parse().unwrap()
        );
    }

    #[test]
    fn a_missing_or_broken_flags_record_means_no_capabilities() {
        assert_eq!(peer(None).flags, 0);
        assert_eq!(peer(Some("not a number")).flags, 0);
    }
}
