//! The receiving side of Quick Share: a TCP listener that speaks the
//! Nearby Connections handshake, asks the application about the introduction
//! and writes the incoming payloads to disk.

use crate::quickshare::connection::{
    accept_handshake, disconnection, disconnection_ack, keep_alive_ack, paired_key_encryption,
    paired_key_result, read_plain, send_setup_frame, wrap_setup, PeerInfo,
};
use crate::quickshare::crypto::{SecureReader, SecureWriter};
use crate::quickshare::endpoint::os_type_for_device;
use crate::quickshare::error::{QuickShareError, Result};
use crate::quickshare::proto::{consts, nearby, sharing};
use crate::util::filename::{sanitize_path, Rules};
use prost::Message;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::fs::{File, OpenOptions};
use tokio::io::AsyncWriteExt;
use tokio::net::tcp::OwnedWriteHalf;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

/// How long the receiver waits for the application to accept or reject an
/// introduction before rejecting it.
const CONSENT_TIMEOUT: Duration = Duration::from_secs(120);

/// The chunk size the Android implementation uses for file payloads.
pub const FILE_CHUNK_SIZE: usize = 512 * 1024;

/// A file announced in an introduction.
#[derive(Clone, Debug)]
pub struct IncomingFile {
    pub payload_id: i64,
    pub name: String,
    pub size: u64,
    pub mime_type: String,
}

/// A file that was written to disk.
#[derive(Clone, Debug)]
pub struct ReceivedFile {
    pub payload_id: i64,
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub mime_type: String,
}

/// The application's answer to an introduction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Decision {
    Accept,
    Reject,
}

/// What the receiver reports to the application.
pub enum ServerEvent {
    /// The listener is bound; the port is the one to advertise over mDNS.
    Listening { port: u16 },

    /// A sender introduced a transfer. The application must answer through
    /// `respond` within [`CONSENT_TIMEOUT`], otherwise the transfer is
    /// rejected.
    Introduction {
        connection_id: u64,
        peer: PeerInfo,
        pin: String,
        files: Vec<IncomingFile>,
        respond: oneshot::Sender<Decision>,
    },

    /// Bytes of a payload arrived.
    Progress {
        connection_id: u64,
        payload_id: i64,
        transferred: u64,
        total: u64,
    },

    /// A payload was written completely.
    FileReceived {
        connection_id: u64,
        file: ReceivedFile,
    },

    /// The sender disconnected cleanly.
    Completed { connection_id: u64 },

    /// The connection failed.
    Failed { connection_id: u64, error: String },
}

pub struct ServerConfig {
    /// The name announced in the connection response.
    pub alias: String,

    /// The device type this receiver claims, see `proto::consts::DEVICE_*`.
    pub device_type: i32,

    /// The port to bind; 0 picks an ephemeral one.
    pub port: u16,

    /// The directory received files are written to. Created if missing.
    pub save_dir: PathBuf,

    /// Channel the events are emitted on.
    pub event_tx: mpsc::Sender<ServerEvent>,
}

struct ServerState {
    config: ServerConfig,
}

/// The running receiver.
pub struct QuickShareServer {
    port: u16,
    cancel: CancellationToken,
    task: JoinHandle<()>,
}

impl QuickShareServer {
    pub async fn start(config: ServerConfig) -> Result<Self> {
        tokio::fs::create_dir_all(&config.save_dir)
            .await
            .map_err(|error| {
                QuickShareError::Io(std::io::Error::new(
                    error.kind(),
                    format!(
                        "cannot create the destination {}: {error}",
                        config.save_dir.display()
                    ),
                ))
            })?;

        let listener = bind_listener(config.port).await?;
        let port = listener.local_addr()?.port();
        let _ = config.event_tx.send(ServerEvent::Listening { port }).await;

        let cancel = CancellationToken::new();
        let state = Arc::new(ServerState { config });
        let task = tokio::spawn(accept_loop(listener, state, cancel.clone()));

        Ok(Self { port, cancel, task })
    }

    /// The port the listener is bound to.
    pub fn port(&self) -> u16 {
        self.port
    }

    pub async fn stop(self) {
        self.cancel.cancel();
        self.task.abort();
    }
}

impl Drop for QuickShareServer {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.task.abort();
    }
}

/// Binds a dual-stack socket when the platform has one, so a peer that
/// resolved only the IPv6 address of this device can still connect. Falls back
/// to IPv4 where IPv6 sockets are unavailable or v6-only.
async fn bind_listener(port: u16) -> std::io::Result<TcpListener> {
    use socket2::{Domain, Protocol, Socket, Type};

    let dual_stack = || -> std::io::Result<TcpListener> {
        let socket = Socket::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP))?;
        socket.set_only_v6(false)?;
        // Connections of a previous run can linger in FIN-WAIT/TIME-WAIT on
        // the same port; without this a restart fails with "address in use".
        socket.set_reuse_address(true)?;
        socket.set_nonblocking(true)?;
        socket.bind(&std::net::SocketAddr::from((std::net::Ipv6Addr::UNSPECIFIED, port)).into())?;
        socket.listen(1024)?;
        TcpListener::from_std(socket.into())
    };
    if let Ok(listener) = dual_stack() {
        return Ok(listener);
    }
    let ipv4 = || -> std::io::Result<TcpListener> {
        let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
        socket.set_reuse_address(true)?;
        socket.set_nonblocking(true)?;
        socket.bind(&std::net::SocketAddr::from((std::net::Ipv4Addr::UNSPECIFIED, port)).into())?;
        socket.listen(1024)?;
        TcpListener::from_std(socket.into())
    };
    ipv4()
}

async fn accept_loop(listener: TcpListener, state: Arc<ServerState>, cancel: CancellationToken) {
    let mut next_id = 0u64;
    loop {
        let accepted = tokio::select! {
            _ = cancel.cancelled() => break,
            accepted = listener.accept() => accepted,
        };
        let (stream, address) = match accepted {
            Ok(accepted) => accepted,
            Err(error) => {
                tracing::warn!("Quick Share accept failed: {error}");
                continue;
            }
        };
        next_id += 1;
        let connection_id = next_id;
        let state = state.clone();
        tokio::spawn(async move {
            serve(stream, address, connection_id, &state).await;
        });
    }
}

async fn serve(stream: TcpStream, address: SocketAddr, connection_id: u64, state: &ServerState) {
    let result = serve_inner(stream, address, connection_id, state).await;
    match result {
        Ok(()) => {
            let _ = state
                .config
                .event_tx
                .send(ServerEvent::Completed { connection_id })
                .await;
        }
        Err(QuickShareError::Io(error))
            if matches!(
                error.kind(),
                std::io::ErrorKind::UnexpectedEof
                    | std::io::ErrorKind::ConnectionReset
                    | std::io::ErrorKind::BrokenPipe
            ) =>
        {
            let _ = state
                .config
                .event_tx
                .send(ServerEvent::Failed {
                    connection_id,
                    error: error.to_string(),
                })
                .await;
        }
        Err(error) => {
            tracing::warn!("Quick Share connection {connection_id} failed: {error}");
            let _ = state
                .config
                .event_tx
                .send(ServerEvent::Failed {
                    connection_id,
                    error: error.to_string(),
                })
                .await;
        }
    }
}

struct OpenFile {
    file: File,
    path: PathBuf,
    received: u64,
    meta: IncomingFile,
}

async fn serve_inner(
    mut stream: TcpStream,
    address: SocketAddr,
    connection_id: u64,
    state: &ServerState,
) -> Result<()> {
    let request = read_plain(&mut stream).await?;
    let v1 = request
        .v1
        .ok_or_else(|| QuickShareError::protocol("empty connection request"))?;
    if v1.r#type != Some(consts::FRAME_CONNECTION_REQUEST) {
        return Err(QuickShareError::protocol(format!(
            "expected a connection request, got {:?}",
            v1.r#type
        )));
    }
    let request = v1
        .connection_request
        .ok_or_else(|| QuickShareError::protocol("empty connection request"))?;

    let outcome = accept_handshake(
        &mut stream,
        &request,
        os_type_for_device(state.config.device_type),
    )
    .await?;
    let mut peer = outcome.peer;
    peer.address = Some(address);
    let pin = outcome.keys.pin();
    tracing::info!(
        "Quick Share sender {:?} connected from {address}; PIN {pin}",
        peer.name
    );

    let (read_half, write_half) = stream.into_split();
    let mut reader = SecureReader::new(read_half, &outcome.keys);
    let mut writer = SecureWriter::new(write_half, &outcome.keys);
    let mut session = Session::new(connection_id, peer, pin, state);

    // Both sides offer a paired key after the connection response; the
    // exchange is what lets the sender continue to the introduction.
    send_setup_frame(&mut writer, &paired_key_encryption()).await?;

    loop {
        let frame = reader.recv().await?;
        let Some(v1) = frame.v1 else { continue };
        match v1.r#type {
            Some(consts::FRAME_KEEP_ALIVE) => {
                let acknowledged = v1
                    .keep_alive
                    .and_then(|keep_alive| keep_alive.ack)
                    .unwrap_or(false);
                if !acknowledged {
                    writer.send(&keep_alive_ack()).await?;
                }
            }
            Some(consts::FRAME_DISCONNECTION) => {
                let (request, ack) = v1
                    .disconnection
                    .map(|disconnection| {
                        (
                            disconnection.request_safe_to_disconnect.unwrap_or(false),
                            disconnection.ack_safe_to_disconnect.unwrap_or(false),
                        )
                    })
                    .unwrap_or((false, false));
                if request && !ack {
                    let _ = writer.send(&disconnection_ack()).await;
                }
                break;
            }
            Some(consts::FRAME_PAYLOAD_TRANSFER) => {
                let Some(transfer) = v1.payload_transfer else {
                    continue;
                };
                let Some(header) = transfer.payload_header else {
                    continue;
                };
                let Some(chunk) = transfer.payload_chunk else {
                    continue;
                };
                session.handle_payload(&mut writer, header, chunk).await?;
                if session.finished {
                    break;
                }
            }
            _ => {}
        }
    }

    session.finish().await?;
    Ok(())
}

struct Session<'a> {
    connection_id: u64,
    peer: PeerInfo,
    pin: String,
    state: &'a ServerState,
    /// Metadata of the announced payloads, by payload ID.
    announced: HashMap<i64, IncomingFile>,
    /// Payload IDs that carry text content instead of a setup frame.
    text_payloads: HashMap<i64, IncomingFile>,
    /// Bytes of an incomplete BYTES payload.
    buffers: HashMap<i64, Vec<u8>>,
    /// Open files of a FILE payload.
    files: HashMap<i64, OpenFile>,
    /// Payloads of the accepted transfer that have not finished yet, so the
    /// connection can be closed once the last one is complete.
    pending: usize,
    accepted: bool,
    finished: bool,
}

impl<'a> Session<'a> {
    fn new(connection_id: u64, peer: PeerInfo, pin: String, state: &'a ServerState) -> Self {
        Self {
            connection_id,
            peer,
            pin,
            state,
            announced: HashMap::new(),
            text_payloads: HashMap::new(),
            buffers: HashMap::new(),
            files: HashMap::new(),
            pending: 0,
            accepted: false,
            finished: false,
        }
    }

    async fn handle_payload(
        &mut self,
        writer: &mut SecureWriter<OwnedWriteHalf>,
        header: nearby::PayloadHeader,
        chunk: nearby::PayloadChunk,
    ) -> Result<()> {
        let Some(payload_id) = header.id else {
            return Err(QuickShareError::protocol("payload without an ID"));
        };
        match header.r#type {
            Some(consts::PAYLOAD_BYTES) => self.handle_bytes(writer, payload_id, chunk).await,
            Some(consts::PAYLOAD_FILE) => self.handle_file(writer, payload_id, chunk).await,
            Some(other) => {
                tracing::debug!("Ignoring payload type {other}");
                Ok(())
            }
            None => Err(QuickShareError::protocol("payload without a type")),
        }
    }

    async fn handle_bytes(
        &mut self,
        writer: &mut SecureWriter<OwnedWriteHalf>,
        payload_id: i64,
        chunk: nearby::PayloadChunk,
    ) -> Result<()> {
        let buffer = self.buffers.entry(payload_id).or_default();
        if let Some(body) = chunk.body {
            buffer.extend_from_slice(&body);
        }
        let last = chunk.flags.unwrap_or_default() & consts::CHUNK_LAST != 0;
        if !last {
            return Ok(());
        }
        let data = self.buffers.remove(&payload_id).unwrap_or_default();

        if let Some(meta) = self.text_payloads.remove(&payload_id) {
            let file = self.write_whole_file(&meta, &data).await?;
            let _ = self
                .state
                .config
                .event_tx
                .send(ServerEvent::FileReceived {
                    connection_id: self.connection_id,
                    file,
                })
                .await;
            self.complete_payload(writer).await?;
            return Ok(());
        }

        self.handle_setup_frame(writer, &data).await
    }

    async fn handle_setup_frame(
        &mut self,
        writer: &mut SecureWriter<OwnedWriteHalf>,
        data: &[u8],
    ) -> Result<()> {
        let frame = sharing::Frame::decode(data)
            .map_err(|error| QuickShareError::protocol(format!("invalid setup frame: {error}")))?;
        let v1 = frame
            .v1
            .ok_or_else(|| QuickShareError::protocol("empty setup frame"))?;

        match v1.r#type {
            Some(consts::SHARE_PAIRED_KEY_ENCRYPTION) => {
                send_setup_frame(writer, &paired_key_result()).await?;
            }
            Some(consts::SHARE_PAIRED_KEY_RESULT) => {}
            Some(consts::SHARE_INTRODUCTION) => {
                let introduction = v1
                    .introduction
                    .ok_or_else(|| QuickShareError::protocol("empty introduction"))?;
                self.handle_introduction(writer, introduction).await?;
            }
            Some(consts::SHARE_CANCEL) => {
                self.finished = true;
            }
            other => tracing::debug!("Ignoring setup frame type {other:?}"),
        }
        Ok(())
    }

    async fn handle_introduction(
        &mut self,
        writer: &mut SecureWriter<OwnedWriteHalf>,
        introduction: sharing::IntroductionFrame,
    ) -> Result<()> {
        let mut files = Vec::new();
        for metadata in &introduction.file_metadata {
            let Some(payload_id) = metadata.payload_id else {
                continue;
            };
            let name = metadata
                .name
                .clone()
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| "received.bin".to_string());
            let file = IncomingFile {
                payload_id,
                name,
                size: metadata.size.unwrap_or_default().max(0) as u64,
                mime_type: metadata
                    .mime_type
                    .clone()
                    .unwrap_or_else(|| "application/octet-stream".to_string()),
            };
            self.announced.insert(payload_id, file.clone());
            files.push(file);
        }

        for metadata in &introduction.text_metadata {
            let Some(payload_id) = metadata.payload_id else {
                continue;
            };
            let title = metadata
                .text_title
                .clone()
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| "text".to_string());
            let file = IncomingFile {
                payload_id,
                name: format!("{title}.txt"),
                size: metadata.size.unwrap_or_default().max(0) as u64,
                mime_type: "text/plain".to_string(),
            };
            self.text_payloads.insert(payload_id, file.clone());
            files.push(file);
        }

        if files.is_empty() {
            return self
                .reject(writer, consts::SHARE_STATUS_UNSUPPORTED_TYPE)
                .await;
        }

        let (respond, decision) = oneshot::channel();
        let sent = self
            .state
            .config
            .event_tx
            .send(ServerEvent::Introduction {
                connection_id: self.connection_id,
                peer: self.peer.clone(),
                pin: self.pin.clone(),
                files,
                respond,
            })
            .await;
        if sent.is_err() {
            return self.reject(writer, consts::SHARE_STATUS_REJECT).await;
        }

        let decision = match tokio::time::timeout(CONSENT_TIMEOUT, decision).await {
            Ok(Ok(decision)) => decision,
            Ok(Err(_)) => Decision::Reject,
            Err(_) => {
                tracing::warn!("Quick Share introduction timed out");
                Decision::Reject
            }
        };
        match decision {
            Decision::Accept => {
                for (payload_id, meta) in &self.announced {
                    let (path, file) =
                        create_unique_file(&self.state.config.save_dir, &meta.name).await?;
                    self.files.insert(
                        *payload_id,
                        OpenFile {
                            file,
                            path,
                            received: 0,
                            meta: meta.clone(),
                        },
                    );
                }
                self.accepted = true;
                self.pending = self.announced.len() + self.text_payloads.len();
                let response = wrap_setup(sharing::V1Frame {
                    r#type: Some(consts::SHARE_RESPONSE),
                    connection_response: Some(sharing::ConnectionResponseFrame {
                        status: Some(consts::SHARE_STATUS_ACCEPT),
                    }),
                    ..Default::default()
                });
                send_setup_frame(writer, &response).await.map(|_| ())
            }
            Decision::Reject => self.reject(writer, consts::SHARE_STATUS_REJECT).await,
        }
    }

    async fn reject(
        &mut self,
        writer: &mut SecureWriter<OwnedWriteHalf>,
        status: i32,
    ) -> Result<()> {
        let response = wrap_setup(sharing::V1Frame {
            r#type: Some(consts::SHARE_RESPONSE),
            connection_response: Some(sharing::ConnectionResponseFrame {
                status: Some(status),
            }),
            ..Default::default()
        });
        send_setup_frame(writer, &response).await?;
        writer.send(&disconnection()).await?;
        self.finished = true;
        Ok(())
    }

    async fn handle_file(
        &mut self,
        writer: &mut SecureWriter<OwnedWriteHalf>,
        payload_id: i64,
        chunk: nearby::PayloadChunk,
    ) -> Result<()> {
        if !self.accepted {
            return Err(QuickShareError::protocol(
                "the peer sent a file before the transfer was accepted",
            ));
        }
        let open = self.files.get_mut(&payload_id).ok_or_else(|| {
            QuickShareError::protocol(format!("unannounced payload {payload_id}"))
        })?;
        let offset = chunk.offset.unwrap_or_default().max(0) as u64;
        if offset != open.received {
            return Err(QuickShareError::protocol(format!(
                "chunk at offset {offset} does not follow {} bytes",
                open.received
            )));
        }
        if let Some(body) = chunk.body {
            open.file.write_all(&body).await?;
            open.received += body.len() as u64;
        }
        let total = open.meta.size.max(open.received);
        let _ = self
            .state
            .config
            .event_tx
            .send(ServerEvent::Progress {
                connection_id: self.connection_id,
                payload_id,
                transferred: open.received,
                total,
            })
            .await;

        let last = chunk.flags.unwrap_or_default() & consts::CHUNK_LAST != 0;
        if last {
            let mut open = self.files.remove(&payload_id).expect("checked above");
            open.file.flush().await?;
            let size = open.received;
            let _ = self
                .state
                .config
                .event_tx
                .send(ServerEvent::FileReceived {
                    connection_id: self.connection_id,
                    file: ReceivedFile {
                        payload_id,
                        name: open.meta.name,
                        path: open.path,
                        size,
                        mime_type: open.meta.mime_type,
                    },
                })
                .await;
            self.complete_payload(writer).await?;
        }
        Ok(())
    }

    /// Counts a finished payload and closes the connection once the last one
    /// arrived: the sender waits for the disconnection frame before it shows
    /// the transfer as done.
    async fn complete_payload(&mut self, writer: &mut SecureWriter<OwnedWriteHalf>) -> Result<()> {
        if !self.accepted {
            return Ok(());
        }
        self.pending = self.pending.saturating_sub(1);
        if self.pending == 0 {
            // The peer may already have closed a local transfer, so the
            // goodbye is best effort: the data itself is complete.
            let _ = writer.send(&disconnection()).await;
            self.finished = true;
        }
        Ok(())
    }

    async fn write_whole_file(&self, meta: &IncomingFile, data: &[u8]) -> Result<ReceivedFile> {
        let (path, mut file) = create_unique_file(&self.state.config.save_dir, &meta.name).await?;
        file.write_all(data).await?;
        file.flush().await?;
        Ok(ReceivedFile {
            payload_id: meta.payload_id,
            name: meta.name.clone(),
            path,
            size: data.len() as u64,
            mime_type: meta.mime_type.clone(),
        })
    }

    /// Drops the files of an interrupted transfer, so a partial download is
    /// not mistaken for a complete one.
    async fn finish(&mut self) -> Result<()> {
        for (_, open) in self.files.drain() {
            tracing::warn!(
                "Quick Share payload {} was incomplete: {} bytes, removing it",
                open.meta.name,
                open.received
            );
            drop(open.file);
            let _ = tokio::fs::remove_file(&open.path).await;
        }
        Ok(())
    }
}

/// Creates the file under a name that does not exist yet, appending ` (n)`
/// before the extension on collisions. The reservation is atomic, so two
/// concurrent transfers cannot pick the same name.
async fn create_unique_file(dir: &Path, name: &str) -> Result<(PathBuf, File)> {
    let sanitized = sanitize_path(name, Rules::Universal);
    let sanitized = if sanitized.is_empty() {
        "received.bin".to_string()
    } else {
        sanitized
    };
    let (stem, extension) = match sanitized.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() && !extension.is_empty() => {
            (stem.to_string(), format!(".{extension}"))
        }
        _ => (sanitized, String::new()),
    };

    for attempt in 0..1000 {
        let candidate = if attempt == 0 {
            format!("{stem}{extension}")
        } else {
            format!("{stem} ({attempt}){extension}")
        };
        let path = dir.join(candidate);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .await
        {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Err(QuickShareError::protocol(
        "no free file name in the destination directory",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quickshare::connection::{offline, setup_frame, wrap};

    #[tokio::test]
    async fn unique_names_do_not_collide() {
        let dir = std::env::temp_dir().join(format!(
            "localsend-qs-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        tokio::fs::create_dir_all(&dir).await.unwrap();

        let (first, _) = create_unique_file(&dir, "photo.jpg").await.unwrap();
        let (second, _) = create_unique_file(&dir, "photo.jpg").await.unwrap();

        assert_eq!(first.file_name().unwrap(), "photo.jpg");
        assert_eq!(second.file_name().unwrap(), "photo (1).jpg");

        tokio::fs::remove_dir_all(&dir).await.unwrap();
    }

    #[tokio::test]
    async fn parent_traversal_is_sanitized() {
        let dir = std::env::temp_dir().join(format!(
            "localsend-qs-trav-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        tokio::fs::create_dir_all(&dir).await.unwrap();

        let (path, _) = create_unique_file(&dir, "../../etc/passwd").await.unwrap();
        assert_eq!(path.parent().unwrap(), dir);
        assert_eq!(path.file_name().unwrap(), "passwd");

        tokio::fs::remove_dir_all(&dir).await.unwrap();
    }

    #[test]
    fn offline_frames_are_built() {
        assert!(matches!(offline(consts::FRAME_KEEP_ALIVE).r#type, Some(5)));
        assert!(matches!(wrap(offline(5)).version, Some(1)));
        assert!(matches!(setup_frame(1).r#type, Some(1)));
    }
}
