//! The sending side of Quick Share: connect, handshake, introduce the
//! payloads and stream them.

use crate::quickshare::connection::{
    connect_handshake, disconnection, disconnection_ack, disconnection_request, keep_alive,
    keep_alive_ack, new_payload_id, paired_key_encryption, paired_key_result, payload_frame,
    send_bytes_with_id, send_setup_frame, wrap_setup, PeerInfo,
};
use crate::quickshare::crypto::{SecureReader, SecureWriter};
use crate::quickshare::endpoint::{EndpointId, QuickShareDevice};
use crate::quickshare::error::{QuickShareError, Result};
use crate::quickshare::proto::{consts, nearby, sharing};
use crate::quickshare::server::FILE_CHUNK_SIZE;
use prost::Message;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::fs::File;
use tokio::io::AsyncReadExt;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, Mutex};
use tokio_util::sync::CancellationToken;

/// How long to wait for the TCP connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// How long to wait for the receiver to answer an introduction. The user has
/// to pick up the phone, so this is generous.
const CONSENT_TIMEOUT: Duration = Duration::from_secs(120);

/// How long to wait for the paired-key result before continuing anyway.
const PAIRED_KEY_TIMEOUT: Duration = Duration::from_secs(10);

/// What to send.
#[derive(Clone, Debug)]
pub enum SendItem {
    File(PathBuf),
    Text(String),
}

pub struct SendConfig {
    /// The name shown to the receiver.
    pub alias: String,

    /// The device type to claim, see `proto::consts::DEVICE_*`.
    pub device_type: i32,

    /// This device's endpoint ID.
    pub endpoint_id: EndpointId,

    /// What to send. Empty lists are rejected.
    pub items: Vec<SendItem>,
}

#[derive(Clone, Debug)]
pub enum SendEvent {
    /// The handshake completed. The PIN is the one the receiver shows.
    Connected { peer: PeerInfo, pin: String },

    /// Bytes of the announced payloads were sent.
    Progress { transferred: u64, total: u64 },

    /// The peer accepted and the payloads were sent.
    Finished,

    /// The transfer failed.
    Failed(String),
}

enum Incoming {
    // Boxed: a sharing frame is several hundred bytes, most of them inline
    // sub-messages this side only decodes when it needs them.
    Setup(Box<sharing::Frame>),
    Disconnected,
    Failed(String),
}

/// Aborts the reader and keep-alive tasks when the send path returns, so an
/// early error cannot leave a task holding the writer forever.
struct Tasks(Vec<tokio::task::JoinHandle<()>>);

impl Drop for Tasks {
    fn drop(&mut self) {
        for task in &self.0 {
            task.abort();
        }
    }
}

struct Outgoing {
    name: String,
    size: u64,
    payload_id: i64,
    kind: OutgoingKind,
}

enum OutgoingKind {
    File(PathBuf),
    Text(Vec<u8>),
}

/// Sends the items to `device`, reporting progress on `event_tx`.
pub async fn send(
    config: SendConfig,
    device: &QuickShareDevice,
    event_tx: Option<mpsc::Sender<SendEvent>>,
    cancel: CancellationToken,
) -> Result<()> {
    let result = send_inner(config, device, &event_tx, cancel).await;
    match &result {
        Ok(()) => emit(&event_tx, SendEvent::Finished).await,
        Err(error) => {
            tracing::warn!("Quick Share send to {} failed: {error}", device.name);
            emit(&event_tx, SendEvent::Failed(error.to_string())).await;
        }
    }
    result
}

async fn send_inner(
    config: SendConfig,
    device: &QuickShareDevice,
    event_tx: &Option<mpsc::Sender<SendEvent>>,
    cancel: CancellationToken,
) -> Result<()> {
    let address = device
        .dial_address()
        .ok_or_else(|| QuickShareError::protocol("the device has no usable address"))?;

    let mut outgoing = Vec::with_capacity(config.items.len());
    for item in &config.items {
        outgoing.push(prepare_item(item).await?);
    }
    if outgoing.is_empty() {
        return Err(QuickShareError::protocol("nothing to send"));
    }

    let mut stream =
        tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((address, device.port)))
            .await
            .map_err(|_| QuickShareError::protocol("the connection timed out"))??;
    let local_address = stream.local_addr().ok();

    let outcome = connect_handshake(
        &mut stream,
        &config.alias,
        &config.endpoint_id,
        config.device_type,
        local_address,
    )
    .await?;
    let pin = outcome.keys.pin();
    emit(
        event_tx,
        SendEvent::Connected {
            peer: PeerInfo {
                endpoint_id: device.endpoint_id.clone(),
                name: device.name.clone(),
                device_type: device.device_type,
                address: None,
            },
            pin: pin.clone(),
        },
    )
    .await;
    tracing::info!("Quick Share handshake with {} done; PIN {pin}", device.name);

    let peer_safe_to_disconnect = outcome.peer_safe_to_disconnect >= 1;
    let (read_half, write_half) = stream.into_split();
    let reader = SecureReader::new(read_half, &outcome.keys);
    let writer = Arc::new(Mutex::new(SecureWriter::new(write_half, &outcome.keys)));
    let (incoming_tx, mut incoming_rx) = mpsc::channel(16);
    let reader_task = tokio::spawn(read_loop(reader, writer.clone(), incoming_tx));
    let keep_alive_task = tokio::spawn(keep_alive_loop(writer.clone()));
    // Abort both tasks on every exit path, including the early returns while
    // the receiver is still deciding.
    let _tasks = Tasks(vec![reader_task, keep_alive_task]);

    // The paired-key exchange only exists to let two devices that know each
    // other skip the confirmation. We never know the peer, so the offer is
    // placeholder data and the result we answer with is always UNABLE.
    {
        let mut writer = writer.lock().await;
        send_setup_frame(&mut writer, &paired_key_encryption()).await?;
    }
    let _ = tokio::time::timeout(
        PAIRED_KEY_TIMEOUT,
        wait_for_setup(&mut incoming_rx, |v1| {
            matches!(v1.r#type, Some(consts::SHARE_PAIRED_KEY_RESULT))
        }),
    )
    .await;

    // Announce the payloads.
    let introduction = introduction_frame(&outgoing);
    {
        let mut writer = writer.lock().await;
        send_setup_frame(&mut writer, &introduction).await?;
    }

    let accepted = tokio::select! {
        _ = cancel.cancelled() => false,
        response = tokio::time::timeout(CONSENT_TIMEOUT, wait_for_setup(&mut incoming_rx, |v1| {
            matches!(v1.r#type, Some(consts::SHARE_RESPONSE))
        })) => {
            match response {
                Ok(Some(v1)) => match v1.connection_response.and_then(|r| r.status) {
                    Some(consts::SHARE_STATUS_ACCEPT) => true,
                    Some(consts::SHARE_STATUS_NOT_ENOUGH_SPACE) => {
                        return Err(QuickShareError::Rejected("not enough space".into()));
                    }
                    Some(consts::SHARE_STATUS_UNSUPPORTED_TYPE) => {
                        return Err(QuickShareError::Rejected(
                            "the receiver does not support these payloads".into(),
                        ));
                    }
                    Some(consts::SHARE_STATUS_TIMED_OUT) => {
                        return Err(QuickShareError::Rejected("the receiver timed out".into()));
                    }
                    _ => false,
                },
                _ => false,
            }
        }
    };

    if !accepted {
        let mut writer = writer.lock().await;
        let _ = writer.send(&disconnection()).await;
        return Err(QuickShareError::Rejected("the receiver declined".into()));
    }

    let total: u64 = outgoing.iter().map(|item| item.size).sum();
    let mut transferred = 0u64;
    {
        let mut transfer = Transfer {
            writer: &writer,
            transferred: &mut transferred,
            total,
            event_tx,
            incoming: &mut incoming_rx,
            cancel: &cancel,
        };
        for item in &outgoing {
            let sent = match &item.kind {
                OutgoingKind::File(path) => {
                    transfer
                        .send_file(item.payload_id, &item.name, path)
                        .await?
                }
                OutgoingKind::Text(text) => {
                    let mut writer = writer.lock().await;
                    send_bytes_with_id(&mut *writer, item.payload_id, text).await?;
                    let sent = text.len() as u64;
                    *transfer.transferred += sent;
                    emit(
                        transfer.event_tx,
                        SendEvent::Progress {
                            transferred: *transfer.transferred,
                            total,
                        },
                    )
                    .await;
                    sent
                }
            };
            tracing::debug!("Sent {} bytes of {:?}", sent, item.name);
        }
    }

    complete_transfer(&writer, &mut incoming_rx, peer_safe_to_disconnect, total).await
}

async fn read_loop(
    mut reader: SecureReader<OwnedReadHalf>,
    writer: Arc<Mutex<SecureWriter<OwnedWriteHalf>>>,
    incoming: mpsc::Sender<Incoming>,
) {
    let mut buffers: HashMap<i64, Vec<u8>> = HashMap::new();
    loop {
        let frame = match reader.recv().await {
            Ok(frame) => frame,
            Err(error) => {
                let _ = incoming.send(Incoming::Failed(error.to_string())).await;
                break;
            }
        };
        let Some(v1) = frame.v1 else { continue };
        match v1.r#type {
            Some(consts::FRAME_KEEP_ALIVE) => {
                let acknowledged = v1
                    .keep_alive
                    .and_then(|keep_alive| keep_alive.ack)
                    .unwrap_or(false);
                if !acknowledged {
                    let mut writer = writer.lock().await;
                    if writer.send(&keep_alive_ack()).await.is_err() {
                        break;
                    }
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
                // A peer that asks before leaving is waiting for this reply
                // so it can finish writing its payloads. Answer first, then
                // report the close.
                if request && !ack {
                    let mut writer = writer.lock().await;
                    let _ = writer.send(&disconnection_ack()).await;
                }
                let _ = incoming.send(Incoming::Disconnected).await;
                break;
            }
            Some(consts::FRAME_PAYLOAD_TRANSFER) => {
                let Some(transfer) = v1.payload_transfer else {
                    continue;
                };
                let Some(header) = transfer.payload_header else {
                    continue;
                };
                if header.r#type != Some(consts::PAYLOAD_BYTES) {
                    continue;
                }
                let Some(payload_id) = header.id else {
                    continue;
                };
                let Some(chunk) = transfer.payload_chunk else {
                    continue;
                };
                let buffer = buffers.entry(payload_id).or_default();
                if let Some(body) = chunk.body {
                    buffer.extend_from_slice(&body);
                }
                if chunk.flags.unwrap_or_default() & consts::CHUNK_LAST != 0 {
                    let data = buffers.remove(&payload_id).unwrap_or_default();
                    if let Ok(frame) = sharing::Frame::decode(data.as_slice()) {
                        // The receiver offers its own paired key; without an
                        // answer it never accepts the introduction.
                        if frame.v1.as_ref().and_then(|v1| v1.r#type)
                            == Some(consts::SHARE_PAIRED_KEY_ENCRYPTION)
                        {
                            let mut writer = writer.lock().await;
                            if send_setup_frame(&mut *writer, &paired_key_result())
                                .await
                                .is_err()
                            {
                                break;
                            }
                        }
                        if incoming
                            .send(Incoming::Setup(Box::new(frame)))
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

async fn wait_for_setup(
    incoming: &mut mpsc::Receiver<Incoming>,
    predicate: impl Fn(&sharing::V1Frame) -> bool,
) -> Option<sharing::V1Frame> {
    while let Some(message) = incoming.recv().await {
        match message {
            Incoming::Setup(frame) => {
                if let Some(v1) = frame.v1 {
                    if predicate(&v1) {
                        return Some(v1);
                    }
                }
            }
            Incoming::Disconnected => return None,
            Incoming::Failed(error) => {
                tracing::warn!("Quick Share reader failed while waiting: {error}");
                return None;
            }
        }
    }
    None
}

/// True when a setup frame is the receiver's cancellation.
fn is_cancel(frame: &sharing::Frame) -> bool {
    frame.v1.as_ref().and_then(|v1| v1.r#type) == Some(consts::SHARE_CANCEL)
}

/// Sends a `KEEP_ALIVE` every ten seconds so a long transfer is not mistaken
/// for a dead connection by the receiver's watchdog.
async fn keep_alive_loop(writer: Arc<Mutex<SecureWriter<OwnedWriteHalf>>>) {
    let mut interval = tokio::time::interval(Duration::from_secs(10));
    interval.tick().await;
    loop {
        interval.tick().await;
        let mut writer = writer.lock().await;
        if writer.send(&keep_alive()).await.is_err() {
            break;
        }
    }
}

/// How long the receiver gets to finalize after the last payload byte. Small
/// transfers need a few seconds; bigger ones get a second per 512 KiB chunk,
/// capped so a stalled receiver cannot hold the sender forever.
fn completion_timeout(total: u64) -> Duration {
    let chunk = FILE_CHUNK_SIZE as u64;
    let chunks = total.div_ceil(chunk).max(1);
    Duration::from_millis((chunks * 1_000).clamp(5_000, 60_000))
}

/// Ends the session once every payload is out.
///
/// A receiver that advertises safe-to-disconnect is asked to finish writing
/// and acknowledge; one that does not (version 0) must be allowed to close
/// first, because it treats a sender-initiated disconnect as a failed
/// transfer even when every byte arrived.
async fn complete_transfer(
    writer: &Arc<Mutex<SecureWriter<OwnedWriteHalf>>>,
    incoming: &mut mpsc::Receiver<Incoming>,
    peer_safe_to_disconnect: bool,
    total: u64,
) -> Result<()> {
    if peer_safe_to_disconnect {
        let mut writer = writer.lock().await;
        // The receiver may already have said goodbye; a failed write here
        // must not turn a completed transfer into an error.
        let _ = writer.send(&disconnection_request()).await;
        tracing::debug!("Quick Share payloads are out; asked the receiver to disconnect safely");
    }

    let deadline = tokio::time::Instant::now() + completion_timeout(total);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            tracing::warn!("Quick Share receiver did not confirm the transfer in time");
            return Ok(());
        }
        match tokio::time::timeout(remaining, incoming.recv()).await {
            Ok(Some(Incoming::Disconnected)) => {
                tracing::info!("Quick Share receiver confirmed the transfer");
                return Ok(());
            }
            Ok(None) => return Ok(()),
            Ok(Some(Incoming::Failed(error))) => {
                // A receiver that negotiated safe-to-disconnect answers the
                // request before closing. A bare close means it never reached
                // the finalize step, which is reported as a failed transfer on
                // its side even though every byte arrived.
                if peer_safe_to_disconnect {
                    return Err(QuickShareError::protocol(format!(
                        "the receiver closed the connection without confirming the transfer: {error}"
                    )));
                }
                tracing::debug!("Quick Share connection ended while finishing: {error}");
                return Ok(());
            }
            Ok(Some(Incoming::Setup(frame))) => {
                if is_cancel(&frame) {
                    return Err(QuickShareError::Rejected(
                        "the receiver cancelled the transfer".into(),
                    ));
                }
            }
            Err(_) => {
                tracing::warn!("Quick Share receiver did not confirm the transfer in time");
                return Ok(());
            }
        }
    }
}

async fn prepare_item(item: &SendItem) -> Result<Outgoing> {
    match item {
        SendItem::File(path) => {
            let metadata = tokio::fs::metadata(path).await?;
            if !metadata.is_file() {
                return Err(QuickShareError::protocol(format!(
                    "{} is not a file",
                    path.display()
                )));
            }
            Ok(Outgoing {
                name: path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| "file".to_string()),
                size: metadata.len(),
                payload_id: new_payload_id(),
                kind: OutgoingKind::File(path.clone()),
            })
        }
        SendItem::Text(text) => Ok(Outgoing {
            name: text
                .lines()
                .next()
                .unwrap_or("Text")
                .chars()
                .take(64)
                .collect(),
            size: text.len() as u64,
            payload_id: new_payload_id(),
            kind: OutgoingKind::Text(text.as_bytes().to_vec()),
        }),
    }
}

fn introduction_frame(outgoing: &[Outgoing]) -> sharing::Frame {
    let mut file_metadata = Vec::new();
    let mut text_metadata = Vec::new();
    for item in outgoing {
        match &item.kind {
            OutgoingKind::File(path) => {
                let mime_type = guess_mime(path);
                file_metadata.push(sharing::FileMetadata {
                    name: Some(item.name.clone()),
                    r#type: Some(file_type(&mime_type)),
                    payload_id: Some(item.payload_id),
                    size: Some(item.size as i64),
                    mime_type: Some(mime_type),
                    id: Some(item.payload_id),
                    parent_folder: None,
                    attachment_hash: None,
                    is_sensitive_content: Some(false),
                });
            }
            OutgoingKind::Text(text) => {
                let text = String::from_utf8_lossy(text);
                let is_url = text.starts_with("http://") || text.starts_with("https://");
                text_metadata.push(sharing::TextMetadata {
                    text_title: Some(item.name.clone()),
                    r#type: Some(if is_url { 2 } else { 1 }),
                    payload_id: Some(item.payload_id),
                    size: Some(item.size as i64),
                    id: Some(item.payload_id),
                    is_sensitive_text: Some(false),
                });
            }
        }
    }

    wrap_setup(sharing::V1Frame {
        r#type: Some(consts::SHARE_INTRODUCTION),
        introduction: Some(sharing::IntroductionFrame {
            file_metadata,
            text_metadata,
            // Stock receivers expect the use case even on a plain LAN send.
            use_case: Some(consts::SHARE_USE_CASE_NEARBY_SHARE),
            ..Default::default()
        }),
        ..Default::default()
    })
}

/// The state a payload stream needs while the reader task keeps answering
/// keep-alives and the user may cancel.
struct Transfer<'a> {
    writer: &'a Arc<Mutex<SecureWriter<OwnedWriteHalf>>>,
    transferred: &'a mut u64,
    total: u64,
    event_tx: &'a Option<mpsc::Sender<SendEvent>>,
    incoming: &'a mut mpsc::Receiver<Incoming>,
    cancel: &'a CancellationToken,
}

impl Transfer<'_> {
    async fn send_file(&mut self, payload_id: i64, name: &str, path: &Path) -> Result<u64> {
        let mut file = File::open(path).await?;
        let size = file.metadata().await?.len();
        let mut offset = 0u64;
        let mut buffer = vec![0u8; FILE_CHUNK_SIZE];

        loop {
            tokio::select! {
                _ = self.cancel.cancelled() => {
                    return Err(QuickShareError::Cancelled);
                }
                message = self.incoming.recv() => {
                    match message {
                        Some(Incoming::Disconnected) | None => {
                            return Err(QuickShareError::Rejected("the receiver disconnected".into()));
                        }
                        Some(Incoming::Failed(error)) => return Err(QuickShareError::protocol(error)),
                        Some(Incoming::Setup(frame)) => {
                            if is_cancel(&frame) {
                                return Err(QuickShareError::Rejected(
                                    "the receiver cancelled the transfer".into(),
                                ));
                            }
                            continue;
                        }
                    }
                }
                read = file.read(&mut buffer) => {
                    let read = read?;
                    let last = read == 0;
                    let header = nearby::PayloadHeader {
                        id: Some(payload_id),
                        r#type: Some(consts::PAYLOAD_FILE),
                        total_size: Some(size as i64),
                        is_sensitive: Some(false),
                        file_name: Some(name.to_string()),
                        parent_folder: None,
                        last_modified_timestamp_millis: None,
                    };
                    let chunk = nearby::PayloadChunk {
                        flags: Some(if last { consts::CHUNK_LAST } else { 0 }),
                        offset: Some(offset as i64),
                        body: if last { None } else { Some(buffer[..read].to_vec()) },
                        index: None,
                    };
                    {
                        let mut writer = self.writer.lock().await;
                        writer.send(&payload_frame(header, chunk)).await?;
                    }

                    if last {
                        emit(
                            self.event_tx,
                            SendEvent::Progress {
                                transferred: *self.transferred,
                                total: self.total,
                            },
                        )
                        .await;
                        return Ok(size);
                    }
                    offset += read as u64;
                    *self.transferred += read as u64;
                    emit(
                        self.event_tx,
                        SendEvent::Progress {
                            transferred: *self.transferred,
                            total: self.total,
                        },
                    )
                    .await;
                }
            }
        }
    }
}
fn file_type(mime_type: &str) -> i32 {
    if mime_type.starts_with("image/") {
        1
    } else if mime_type.starts_with("video/") {
        2
    } else if mime_type.starts_with("audio/") {
        4
    } else if mime_type == "application/vnd.android.package-archive" {
        3
    } else {
        0
    }
}

fn guess_mime(path: &Path) -> String {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mime = match extension.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "pdf" => "application/pdf",
        "txt" => "text/plain",
        "apk" => "application/vnd.android.package-archive",
        _ => "application/octet-stream",
    };
    mime.to_string()
}

async fn emit(event_tx: &Option<mpsc::Sender<SendEvent>>, event: SendEvent) {
    if let Some(event_tx) = event_tx {
        let _ = event_tx.send(event).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn introduction_lists_every_item() {
        let outgoing = vec![
            Outgoing {
                name: "photo.jpg".to_string(),
                size: 10,
                payload_id: 1,
                kind: OutgoingKind::File(PathBuf::from("/tmp/photo.jpg")),
            },
            Outgoing {
                name: "hello".to_string(),
                size: 5,
                payload_id: 2,
                kind: OutgoingKind::Text(b"hello".to_vec()),
            },
        ];

        let frame = introduction_frame(&outgoing);
        let introduction = frame.v1.unwrap().introduction.unwrap();
        assert_eq!(introduction.file_metadata.len(), 1);
        assert_eq!(introduction.text_metadata.len(), 1);
        assert_eq!(
            introduction.file_metadata[0].mime_type.as_deref(),
            Some("image/jpeg")
        );
        assert_eq!(introduction.text_metadata[0].r#type, Some(1));
        // Stock receivers key attachments by these ids, not only by payload id.
        assert_eq!(introduction.file_metadata[0].id, Some(1));
        assert_eq!(introduction.text_metadata[0].id, Some(2));
        assert_eq!(
            introduction.use_case,
            Some(consts::SHARE_USE_CASE_NEARBY_SHARE)
        );
    }

    #[test]
    fn mime_types_are_guessed() {
        assert_eq!(guess_mime(Path::new("a.PNG")), "image/png");
        assert_eq!(
            guess_mime(Path::new("a.unknown")),
            "application/octet-stream"
        );
    }

    #[test]
    fn completion_timeout_scales_with_the_transfer() {
        assert_eq!(completion_timeout(0), Duration::from_secs(5));
        assert_eq!(completion_timeout(600 * 1024), Duration::from_secs(5));
        assert_eq!(
            completion_timeout(10 * 1024 * 1024),
            Duration::from_secs(20)
        );
        assert_eq!(
            completion_timeout(10 * 1024 * 1024 * 1024),
            Duration::from_secs(60)
        );
    }
}
