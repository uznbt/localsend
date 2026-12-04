//! mDNS discovery of Quick Share receivers.
//!
//! Receivers advertise `_FC9F5ED42C8A._tcp` with the endpoint name in the
//! instance label and the device information in the `n` TXT record. There is
//! no separate discovery protocol: the payload is the advertisement.

use crate::quickshare::endpoint::{
    endpoint_id_from_instance, mdns_instance_name, parse_endpoint_info, EndpointId, EndpointInfo,
    QuickShareDevice, SERVICE_TYPE,
};
use crate::quickshare::error::{QuickShareError, Result};
use mdns_sd::{Receiver, ServiceDaemon, ServiceEvent, ServiceInfo};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

/// Configuration of the advertisement and the browse.
pub struct DiscoveryConfig {
    /// The name shown to other devices. Also announced in the endpoint info.
    pub alias: String,

    /// The advertised device type, see `proto::consts::DEVICE_*`.
    pub device_type: i32,

    /// The port of this device's Quick Share TCP server.
    pub port: u16,

    /// This device's endpoint ID. Also used to filter out our own
    /// advertisement.
    pub endpoint_id: EndpointId,

    /// Channel on which discovery events are emitted. `None` when the
    /// application only polls [`QuickShareDiscovery::devices`].
    pub event_tx: Option<mpsc::Sender<DiscoveryEvent>>,

    /// Whether this device advertises itself. A pure browser (e.g. a sender
    /// looking for receivers) does not need to.
    pub advertise: bool,
}

#[derive(Clone, Debug)]
pub enum DiscoveryEvent {
    /// A receiver was resolved.
    Found(QuickShareDevice),

    /// A receiver disappeared from mDNS.
    Lost { endpoint_id: String },

    /// The browse stopped, e.g. because the mDNS daemon died.
    Failed(String),
}

/// The running advertisement and browse.
pub struct QuickShareDiscovery {
    daemon: ServiceDaemon,
    fullname: Option<String>,
    devices: Arc<Mutex<HashMap<String, QuickShareDevice>>>,
    cancel: CancellationToken,
    task: JoinHandle<()>,
}

impl QuickShareDiscovery {
    /// Starts advertising this device and browsing for receivers.
    pub async fn start(config: DiscoveryConfig) -> Result<Self> {
        let daemon =
            ServiceDaemon::new().map_err(|error| QuickShareError::Mdns(error.to_string()))?;

        let mut fullname = None;
        if config.advertise {
            let info = EndpointInfo {
                name: config.alias.clone(),
                device_type: config.device_type,
            };
            let properties = HashMap::from([(
                "n".to_string(),
                crate::util::base64::encode(info.serialize()),
            )]);
            let service = ServiceInfo::new(
                SERVICE_TYPE,
                &mdns_instance_name(&config.endpoint_id),
                &local_hostname(),
                "",
                config.port,
                Some(properties),
            )
            .map_err(|error| QuickShareError::Mdns(error.to_string()))?
            .enable_addr_auto();
            fullname = Some(service.get_fullname().to_string());
            daemon
                .register(service)
                .map_err(|error| QuickShareError::Mdns(error.to_string()))?;
        }

        let events = daemon
            .browse(SERVICE_TYPE)
            .map_err(|error| QuickShareError::Mdns(error.to_string()))?;

        let devices = Arc::new(Mutex::new(HashMap::new()));
        let cancel = CancellationToken::new();
        let own_id = String::from_utf8_lossy(&config.endpoint_id).to_string();
        let task = tokio::spawn(browse_loop(
            events,
            config.event_tx,
            devices.clone(),
            own_id,
            cancel.clone(),
        ));

        if config.advertise {
            tracing::info!(
                "Quick Share is advertised as {:?} on {} port {}",
                config.alias,
                SERVICE_TYPE,
                config.port
            );
        }

        Ok(Self {
            daemon,
            fullname,
            devices,
            cancel,
            task,
        })
    }

    /// The devices resolved so far, in no particular order.
    pub fn devices(&self) -> Vec<QuickShareDevice> {
        self.devices.lock().unwrap().values().cloned().collect()
    }

    pub fn device(&self, endpoint_id: &str) -> Option<QuickShareDevice> {
        self.devices.lock().unwrap().get(endpoint_id).cloned()
    }

    /// Stops advertising and browsing.
    pub async fn stop(self) {
        self.cancel.cancel();
        self.task.abort();
        if let Some(fullname) = &self.fullname {
            let _ = self.daemon.unregister(fullname);
        }
        let _ = self.daemon.shutdown();
    }
}

impl Drop for QuickShareDiscovery {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.task.abort();
        let _ = self.daemon.shutdown();
    }
}

async fn browse_loop(
    receiver: Receiver<ServiceEvent>,
    event_tx: Option<mpsc::Sender<DiscoveryEvent>>,
    devices: Arc<Mutex<HashMap<String, QuickShareDevice>>>,
    own_id: String,
    cancel: CancellationToken,
) {
    loop {
        let event = tokio::select! {
            _ = cancel.cancelled() => break,
            event = receiver.recv_async() => match event {
                Ok(event) => event,
                Err(_) => {
                    emit(&event_tx, DiscoveryEvent::Failed("the mDNS browse stopped".into())).await;
                    break;
                }
            },
        };

        match event {
            ServiceEvent::ServiceResolved(service) => {
                let fullname = service.get_fullname();
                let Some(endpoint_id) = instance_of(fullname).and_then(endpoint_id_from_instance)
                else {
                    continue;
                };
                if endpoint_id == own_id {
                    continue;
                }
                let Some(endpoint_info) = service
                    .get_property_val_str("n")
                    .and_then(|encoded| parse_endpoint_info(encoded).ok())
                else {
                    tracing::debug!("Ignoring Quick Share advertisement without endpoint info");
                    continue;
                };

                let mut addresses: Vec<IpAddr> = service
                    .get_addresses()
                    .iter()
                    .map(|address| address.to_ip_addr())
                    .filter(|address| !address.is_loopback() && !is_link_local(address))
                    .collect();
                addresses.sort();
                if addresses.is_empty() || service.get_port() == 0 {
                    continue;
                }
                let name = if endpoint_info.name.is_empty() {
                    endpoint_id.clone()
                } else {
                    endpoint_info.name.clone()
                };
                let device = QuickShareDevice {
                    endpoint_id: endpoint_id.clone(),
                    name,
                    device_type: endpoint_info.device_type,
                    addresses,
                    port: service.get_port(),
                    last_seen: SystemTime::now(),
                };

                let is_new = {
                    let mut devices = devices.lock().unwrap();
                    devices.insert(endpoint_id, device.clone()).is_none()
                };
                if is_new {
                    tracing::info!(
                        "Quick Share device {:?} at {}:{}",
                        device.name,
                        device
                            .dial_address()
                            .map(|address| address.to_string())
                            .unwrap_or_default(),
                        device.port
                    );
                }
                emit(&event_tx, DiscoveryEvent::Found(device)).await;
            }
            ServiceEvent::ServiceRemoved(_, fullname) => {
                let Some(endpoint_id) = instance_of(&fullname).and_then(endpoint_id_from_instance)
                else {
                    continue;
                };
                let removed = devices.lock().unwrap().remove(&endpoint_id).is_some();
                if removed {
                    emit(&event_tx, DiscoveryEvent::Lost { endpoint_id }).await;
                }
            }
            _ => {}
        }
    }
}

async fn emit(event_tx: &Option<mpsc::Sender<DiscoveryEvent>>, event: DiscoveryEvent) {
    if let Some(event_tx) = event_tx {
        let _ = event_tx.send(event).await;
    }
}

/// The instance label of a full service name. Instance names here are
/// base64url, so they contain no escaped dots.
fn instance_of(fullname: &str) -> Option<&str> {
    fullname.split('.').next()
}

fn is_link_local(address: &IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => address.is_link_local(),
        IpAddr::V6(address) => (address.segments()[0] & 0xffc0) == 0xfe80,
    }
}

fn local_hostname() -> String {
    let raw = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| "localsend".to_string());
    let label: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .take(63)
        .collect();
    let label = label.trim_matches('-');
    if label.is_empty() {
        "localsend.local.".to_string()
    } else {
        format!("{label}.local.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_label_is_extracted() {
        let name = mdns_instance_name(b"abcd");
        assert_eq!(
            instance_of(&format!("{name}.{SERVICE_TYPE}")),
            Some(name.as_str())
        );
    }

    #[test]
    fn hostname_is_a_valid_dns_label() {
        let hostname = local_hostname();
        assert!(hostname.ends_with(".local."));
        assert!(!hostname.starts_with('.'));
    }
}
