use crate::api::cancel::RsCancellationToken;
use crate::frb_generated::StreamSink;
use localsend::quickshare::client::{
    self, SendConfig as CoreSendConfig, SendEvent as CoreSendEvent, SendItem,
};
use localsend::quickshare::discovery::{
    DiscoveryConfig, DiscoveryEvent as CoreDiscoveryEvent, QuickShareDiscovery,
};
use localsend::quickshare::server::{
    Decision, QuickShareServer, ServerConfig, ServerEvent as CoreServerEvent,
};
use localsend::quickshare::{EndpointId, QuickShareDevice, random_endpoint_id};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::UNIX_EPOCH;
use tokio::sync::{Mutex, mpsc, oneshot};
use tokio_util::sync::CancellationToken;

/// A device that speaks the Quick Share (Nearby Share) LAN protocol and was
/// seen over mDNS.
pub struct RsQuickShareDevice {
    /// Endpoint ID from the mDNS instance name; identifies the device.
    pub endpoint_id: String,

    /// The name the device advertises.
    pub name: String,

    /// `0` unknown, `1` phone, `2` tablet, `3` laptop (`proto::consts::DEVICE_*`).
    pub device_type: i32,

    /// Addresses the device was resolved to, best first (global IPv6 before
    /// IPv4 before link-local).
    pub addresses: Vec<String>,

    /// Port of the device's Quick Share TCP server.
    pub port: u16,

    /// When the device was last resolved, in milliseconds since the Unix epoch.
    pub last_seen_millis: u64,
}

impl RsQuickShareDevice {
    fn from_device(device: QuickShareDevice) -> Self {
        let last_seen_millis = device
            .last_seen
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as u64)
            .unwrap_or(0);
        Self {
            endpoint_id: device.endpoint_id,
            name: device.name,
            device_type: device.device_type,
            addresses: device.addresses.iter().map(ToString::to_string).collect(),
            port: device.port,
            last_seen_millis,
        }
    }

    fn into_device(self) -> QuickShareDevice {
        let addresses = self
            .addresses
            .iter()
            .filter_map(|address| address.parse().ok())
            .collect();
        QuickShareDevice {
            endpoint_id: self.endpoint_id,
            name: self.name,
            device_type: self.device_type,
            addresses,
            port: self.port,
            last_seen: UNIX_EPOCH + std::time::Duration::from_millis(self.last_seen_millis),
        }
    }
}

/// A file announced by a sender.
pub struct RsQuickShareIncomingFile {
    pub payload_id: i64,
    pub name: String,
    pub size: u64,
    pub mime_type: String,
}

/// A file that was written to disk.
pub struct RsQuickShareReceivedFile {
    pub payload_id: i64,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub mime_type: String,
}

/// An event of the running Quick Share receiver, or of the mDNS discovery.
pub enum RsQuickShareEvent {
    /// A Quick Share device was resolved and can be sent to.
    Device(RsQuickShareDevice),

    /// A device disappeared from mDNS.
    DeviceLost { endpoint_id: String },

    /// A sender asks to transfer files. Must be answered with
    /// [RsQuickShare::respond_introduction] within two minutes.
    Introduction {
        connection_id: u64,
        peer_alias: String,
        peer_device_type: i32,
        pin: String,
        files: Vec<RsQuickShareIncomingFile>,
    },

    Progress {
        connection_id: u64,
        payload_id: i64,
        transferred: u64,
        total: u64,
    },

    FileReceived {
        connection_id: u64,
        file: RsQuickShareReceivedFile,
    },

    Completed { connection_id: u64 },

    Failed { connection_id: u64, error: String },

    /// mDNS browse stopped; the receiver is still reachable directly.
    DiscoveryFailed(String),
}

/// What to send to a Quick Share device.
pub enum RsQuickShareSendItem {
    File(String),
    Text(String),
}

/// Progress of [RsQuickShare::send].
pub enum RsQuickShareSendEvent {
    /// The handshake completed; the receiver shows [RsQuickShareSendEvent::Connected::pin].
    Connected {
        peer_alias: String,
        pin: String,
    },

    Progress {
        transferred: u64,
        total: u64,
    },

    Finished,

    Failed(String),
}

/// The running Quick Share stack: a receiver that files land in [save_dir],
/// and a browse that reports the devices of the local network.
pub struct RsQuickShare {
    alias: String,
    device_type: i32,
    endpoint_id: EndpointId,
    port: u16,
    instance: Arc<QuickShareInstance>,
    server_event_rx: Mutex<Option<mpsc::Receiver<CoreServerEvent>>>,
    discovery_event_rx: Mutex<Option<mpsc::Receiver<CoreDiscoveryEvent>>>,
    pending_introductions: Mutex<std::collections::HashMap<u64, oneshot::Sender<Decision>>>,
}

struct QuickShareInstance {
    /// `None` once stopped: the core types stop by consuming themselves.
    server: Mutex<Option<QuickShareServer>>,
    discovery: Mutex<Option<QuickShareDiscovery>>,
    cancel: CancellationToken,
}

impl QuickShareInstance {
    async fn stop(&self) {
        self.cancel.cancel();
        if let Some(discovery) = self.discovery.lock().await.take() {
            discovery.stop().await;
        }
        if let Some(server) = self.server.lock().await.take() {
            server.stop().await;
        }
    }
}

/// Starts the Quick Share receiver and the mDNS advertisement and browse.
///
/// [device_type] is `1` phone, `2` tablet, `3` laptop. [port] `0` picks an
/// ephemeral one. [advertise] `false` keeps this device invisible to senders
/// while still browsing for receivers.
///
/// Files of accepted transfers are written to [save_dir].
pub async fn start_quickshare(
    alias: String,
    device_type: i32,
    port: u16,
    save_dir: String,
    advertise: bool,
) -> anyhow::Result<RsQuickShare> {
    let (server_event_tx, server_event_rx) = mpsc::channel::<CoreServerEvent>(32);
    let server = QuickShareServer::start(ServerConfig {
        alias: alias.clone(),
        device_type,
        port,
        save_dir: PathBuf::from(save_dir),
        event_tx: server_event_tx,
    })
    .await?;

    let endpoint_id = random_endpoint_id();
    let (discovery_event_tx, discovery_event_rx) = mpsc::channel::<CoreDiscoveryEvent>(32);
    let discovery = QuickShareDiscovery::start(DiscoveryConfig {
        alias: alias.clone(),
        device_type,
        port: server.port(),
        endpoint_id: endpoint_id.clone(),
        event_tx: Some(discovery_event_tx),
        advertise,
    })
    .await?;

    Ok(RsQuickShare {
        alias,
        device_type,
        endpoint_id,
        port: server.port(),
        instance: Arc::new(QuickShareInstance {
            server: Mutex::new(Some(server)),
            discovery: Mutex::new(Some(discovery)),
            cancel: CancellationToken::new(),
        }),
        server_event_rx: Mutex::new(Some(server_event_rx)),
        discovery_event_rx: Mutex::new(Some(discovery_event_rx)),
        pending_introductions: Mutex::new(std::collections::HashMap::new()),
    })
}

impl RsQuickShare {
    /// This device's endpoint ID, as announced over mDNS.
    pub fn endpoint_id(&self) -> String {
        String::from_utf8_lossy(&self.endpoint_id).into_owned()
    }

    /// The port of the receiver.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Emits receiver and discovery events until the stack is stopped.
    /// Can only be listened to once.
    ///
    /// Also returns when the Dart side of the stream is gone (e.g. after a
    /// hot restart), so this call does not keep the receiver alive forever.
    pub async fn listen(&self, sink: StreamSink<RsQuickShareEvent>) {
        let Some(mut server_rx) = self.server_event_rx.lock().await.take() else {
            let _ = sink.add_error(anyhow::anyhow!("Quick Share events already listened to"));
            return;
        };
        let mut discovery_rx = self.discovery_event_rx.lock().await.take();

        let mut server_open = true;
        loop {
            tokio::select! {
                event = server_rx.recv(), if server_open => {
                    match event {
                        Some(event) => {
                            if !self.handle_server_event(&sink, event).await {
                                break;
                            }
                        }
                        None => server_open = false,
                    }
                }
                event = recv_opt(&mut discovery_rx) => {
                    match event {
                        Some(CoreDiscoveryEvent::Found(device)) => {
                            if sink
                                .add(RsQuickShareEvent::Device(RsQuickShareDevice::from_device(device)))
                                .is_err()
                            {
                                break;
                            }
                        }
                        Some(CoreDiscoveryEvent::Lost { endpoint_id }) => {
                            if sink
                                .add(RsQuickShareEvent::DeviceLost { endpoint_id })
                                .is_err()
                            {
                                break;
                            }
                        }
                        Some(CoreDiscoveryEvent::Failed(error)) => {
                            if sink.add(RsQuickShareEvent::DiscoveryFailed(error)).is_err() {
                                break;
                            }
                        }
                        None => discovery_rx = None,
                    }
                }
                _ = self.instance.cancel.cancelled() => break,
            }

            if !server_open && discovery_rx.is_none() {
                break;
            }
        }
    }

    /// Returns whether the sink is still open.
    async fn handle_server_event(
        &self,
        sink: &StreamSink<RsQuickShareEvent>,
        event: CoreServerEvent,
    ) -> bool {
        let event = match event {
            CoreServerEvent::Listening { .. } => return true,
            CoreServerEvent::Introduction {
                connection_id,
                peer,
                pin,
                files,
                respond,
            } => {
                self.pending_introductions
                    .lock()
                    .await
                    .insert(connection_id, respond);
                RsQuickShareEvent::Introduction {
                    connection_id,
                    peer_alias: peer.name,
                    peer_device_type: peer.device_type,
                    pin,
                    files: files
                        .into_iter()
                        .map(|file| RsQuickShareIncomingFile {
                            payload_id: file.payload_id,
                            name: file.name,
                            size: file.size,
                            mime_type: file.mime_type,
                        })
                        .collect(),
                }
            }
            CoreServerEvent::Progress {
                connection_id,
                payload_id,
                transferred,
                total,
            } => RsQuickShareEvent::Progress {
                connection_id,
                payload_id,
                transferred,
                total,
            },
            CoreServerEvent::FileReceived {
                connection_id,
                file,
            } => RsQuickShareEvent::FileReceived {
                connection_id,
                file: RsQuickShareReceivedFile {
                    payload_id: file.payload_id,
                    name: file.name,
                    path: file.path.to_string_lossy().into_owned(),
                    size: file.size,
                    mime_type: file.mime_type,
                },
            },
            CoreServerEvent::Completed { connection_id } => {
                self.pending_introductions.lock().await.remove(&connection_id);
                RsQuickShareEvent::Completed { connection_id }
            }
            CoreServerEvent::Failed {
                connection_id,
                error,
            } => {
                self.pending_introductions.lock().await.remove(&connection_id);
                RsQuickShareEvent::Failed {
                    connection_id,
                    error,
                }
            }
        };
        sink.add(event).is_ok()
    }

    /// Answers an [RsQuickShareEvent::Introduction]. Returns `false` when the
    /// transfer is already gone, e.g. because it timed out.
    pub async fn respond_introduction(&self, connection_id: u64, accept: bool) -> bool {
        let Some(respond) = self
            .pending_introductions
            .lock()
            .await
            .remove(&connection_id)
        else {
            return false;
        };
        respond
            .send(if accept {
                Decision::Accept
            } else {
                Decision::Reject
            })
            .is_ok()
    }

    /// Sends files and/or a text to [device], reporting progress on [sink].
    ///
    /// [RsQuickShareSendEvent::Connected::pin] must match the PIN the
    /// receiver shows; that comparison is the only authentication the
    /// protocol has, so the application has to display it.
    ///
    /// Failures are emitted as [RsQuickShareSendEvent::Failed]: a returned
    /// `Result` of a function taking a [StreamSink] is discarded by
    /// flutter_rust_bridge and would only become an uncaught async error.
    pub async fn send(
        &self,
        device: RsQuickShareDevice,
        items: Vec<RsQuickShareSendItem>,
        sink: StreamSink<RsQuickShareSendEvent>,
        cancel: &RsCancellationToken,
    ) {
        if items.is_empty() {
            let _ = sink.add(RsQuickShareSendEvent::Failed("Nothing to send".into()));
            return;
        }
        let items = items
            .into_iter()
            .map(|item| match item {
                RsQuickShareSendItem::File(path) => SendItem::File(PathBuf::from(path)),
                RsQuickShareSendItem::Text(text) => SendItem::Text(text),
            })
            .collect();

        let (event_tx, mut event_rx) = mpsc::channel::<CoreSendEvent>(32);
        let forward_token = cancel.inner.clone();
        let forward = tokio::spawn(async move {
            while let Some(event) = event_rx.recv().await {
                let event = match event {
                    CoreSendEvent::Connected { peer, pin } => RsQuickShareSendEvent::Connected {
                        peer_alias: peer.name,
                        pin,
                    },
                    CoreSendEvent::Progress {
                        transferred,
                        total,
                    } => RsQuickShareSendEvent::Progress {
                        transferred,
                        total,
                    },
                    CoreSendEvent::Finished => RsQuickShareSendEvent::Finished,
                    CoreSendEvent::Failed(error) => RsQuickShareSendEvent::Failed(error),
                };
                if sink.add(event).is_err() {
                    // Nobody listens anymore: stop instead of sending into
                    // a device whose screen is gone.
                    forward_token.cancel();
                    break;
                }
            }
        });

        let result = client::send(
            CoreSendConfig {
                alias: self.alias.clone(),
                device_type: self.device_type,
                endpoint_id: self.endpoint_id,
                items,
            },
            &device.into_device(),
            Some(event_tx),
            cancel.inner.clone(),
        )
        .await;
        let _ = forward.await;

        if let Err(error) = result {
            tracing::debug!("Quick Share send failed: {error}");
        }
    }

    /// Stops the receiver and the discovery. Does nothing when already
    /// stopped.
    pub async fn stop(&self) {
        self.instance.stop().await;
    }
}

async fn recv_opt<T>(rx: &mut Option<mpsc::Receiver<T>>) -> Option<T> {
    match rx {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}
