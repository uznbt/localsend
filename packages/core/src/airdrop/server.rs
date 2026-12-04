//! The AirDrop receiver: HTTPS `/Discover`, `/Ask` and `/Upload`.
//!
//! The server speaks AirDrop's HTTP API over TLS and writes incoming files to
//! a directory chosen by the caller. It does not decide whether a transfer is
//! wanted: that is the `on_ask` callback, which the UI layer implements. With
//! no callback every transfer is accepted, which matches AirDrop's "Everyone"
//! visibility.
//!
//! An `/Ask` only opens a transfer; the files arrive later on `/Upload` with
//! the same `TransferID`. The ID is single-use and expires, so a connection
//! that goes away cannot leave an upload slot open forever.

use crate::airdrop::cpio;
use crate::airdrop::dvzip;
use crate::airdrop::error::{AirdropError, Result};
use crate::airdrop::protocol::{self, AskRequest, DiscoverRequest, ReceiverInfo};
use crate::airdrop::temp::TempPath;
use crate::airdrop::tls::{self, Identity};
use crate::util::filename;
use futures_util::future::BoxFuture;
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Bytes, Incoming};
use hyper::header::CONTENT_TYPE;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// The largest `/Discover` or `/Ask` body that is read into memory.
const MAX_METADATA_BYTES: usize = 1024 * 1024;
/// The largest number of members one archive may contain.
const MAX_MEMBERS: usize = 512;
const UPLOAD_CONTENT_TYPE: &str = "application/x-dvzip";

/// Decides whether an `/Ask` is accepted. The callback runs on the server's
/// task, so it must not block for long; a UI should answer through a channel
/// and keep the future pending until the user decides.
pub type AskHandler = Arc<dyn Fn(AskRequest) -> BoxFuture<'static, bool> + Send + Sync>;

/// Everything the receiver needs to run.
pub struct ServerConfig {
    /// Address to listen on. Bind the AWDL link-local address in production.
    pub bind: SocketAddr,
    /// The name shown to senders in `/Discover`.
    pub computer_name: String,
    /// The model shown to senders in `/Discover`.
    pub model_name: String,
    /// Where accepted files are written.
    pub destination: PathBuf,
    /// The TLS identity presented to senders.
    pub identity: Identity,
    /// The largest accepted `/Upload` body and decompressed archive.
    pub max_upload_bytes: u64,
    /// How long an accepted `/Ask` waits for its `/Upload`.
    pub transfer_timeout: Duration,
    /// Consent hook; `None` accepts every transfer.
    pub on_ask: Option<AskHandler>,
}

impl ServerConfig {
    pub fn new(bind: SocketAddr, destination: impl Into<PathBuf>, identity: Identity) -> Self {
        Self {
            bind,
            computer_name: "Linux".to_string(),
            model_name: "Linux".to_string(),
            destination: destination.into(),
            identity,
            max_upload_bytes: 16 * 1024 * 1024 * 1024,
            transfer_timeout: Duration::from_secs(120),
            on_ask: None,
        }
    }
}

/// A running receiver. Dropping it stops the accept loop.
pub struct Server {
    local_addr: SocketAddr,
    cancel: CancellationToken,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl Server {
    pub async fn start(config: ServerConfig) -> Result<Self> {
        std::fs::create_dir_all(&config.destination)?;
        let tls = tls::server_config(&config.identity)?;
        let listener = TcpListener::bind(config.bind).await?;
        let local_addr = listener.local_addr()?;
        let state = Arc::new(State {
            config,
            tls,
            transfers: Mutex::new(HashMap::new()),
        });
        let cancel = CancellationToken::new();
        let task = tokio::spawn(accept_loop(listener, state, cancel.clone()));
        Ok(Self {
            local_addr,
            cancel,
            task: Some(task),
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Stops accepting connections and waits for the accept loop to end.
    /// Connections that are already open finish on their own.
    pub async fn shutdown(mut self) {
        self.cancel.cancel();
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

struct State {
    config: ServerConfig,
    tls: Arc<rustls::ServerConfig>,
    /// Accepted transfer IDs and when they stop being valid.
    transfers: Mutex<HashMap<String, Instant>>,
}

async fn accept_loop(listener: TcpListener, state: Arc<State>, cancel: CancellationToken) {
    let acceptor = TlsAcceptor::from(state.tls.clone());
    loop {
        let accepted = tokio::select! {
            _ = cancel.cancelled() => return,
            accepted = listener.accept() => accepted,
        };
        let (stream, peer) = match accepted {
            Ok(accepted) => accepted,
            Err(error) => {
                tracing::debug!("airdrop: accept failed: {error}");
                continue;
            }
        };
        let state = state.clone();
        let acceptor = acceptor.clone();
        tokio::spawn(async move {
            let stream = match tokio::time::timeout(
                Duration::from_secs(10),
                acceptor.accept(stream),
            )
            .await
            {
                Ok(Ok(stream)) => stream,
                Ok(Err(error)) => {
                    tracing::debug!("airdrop: TLS handshake with {peer} failed: {error}");
                    return;
                }
                Err(_) => {
                    tracing::debug!("airdrop: TLS handshake with {peer} timed out");
                    return;
                }
            };
            let service = service_fn(move |request| handle(request, state.clone()));
            if let Err(error) = hyper::server::conn::http1::Builder::new()
                .serve_connection(TokioIo::new(stream), service)
                .await
            {
                tracing::debug!("airdrop: connection with {peer} ended: {error}");
            }
        });
    }
}

async fn handle(
    request: Request<Incoming>,
    state: Arc<State>,
) -> std::result::Result<Response<Full<Bytes>>, std::convert::Infallible> {
    let response = match (request.method(), request.uri().path()) {
        (&Method::POST, "/Discover") => handle_discover(request, &state).await,
        (&Method::POST, "/Ask") => handle_ask(request, &state).await,
        (&Method::POST, "/Upload") => handle_upload(request, &state).await,
        // sharingd answers a bare newline on GET; some senders probe it.
        (&Method::GET, _) => text(StatusCode::OK, "\n"),
        _ => text(StatusCode::NOT_FOUND, ""),
    };
    Ok(response)
}

async fn handle_discover(request: Request<Incoming>, state: &State) -> Response<Full<Bytes>> {
    let body = match read_metadata(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    // The body only matters for Contacts Only, which needs an Apple identity.
    // Parse it anyway so a malformed request is rejected rather than answered.
    if let Err(error) = protocol::from_binary::<DiscoverRequest>(&body) {
        tracing::debug!("airdrop: undecodable /Discover body: {error}");
        return text(StatusCode::BAD_REQUEST, "");
    }
    receiver_info(state)
}

async fn handle_ask(request: Request<Incoming>, state: &State) -> Response<Full<Bytes>> {
    let body = match read_metadata(request).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let ask: AskRequest = match protocol::from_binary(&body) {
        Ok(ask) => ask,
        Err(error) => {
            tracing::debug!("airdrop: undecodable /Ask body: {error}");
            return text(StatusCode::BAD_REQUEST, "");
        }
    };

    let accepted = match &state.config.on_ask {
        Some(handler) => handler(ask.clone()).await,
        None => true,
    };
    if !accepted {
        tracing::info!("airdrop: /Ask refused");
        return text(StatusCode::FORBIDDEN, "");
    }

    if ask
        .transfer_type
        .as_ref()
        .is_some_and(|kind| kind.is_links())
    {
        // A links transfer has no /Upload; the URLs are the whole payload.
        for item in &ask.items {
            tracing::info!("airdrop: received link {item}");
        }
        return receiver_info(state);
    }

    let Some(transfer_id) = ask.transfer_id().filter(|id| !id.is_empty()) else {
        return text(StatusCode::BAD_REQUEST, "");
    };
    if transfer_id.len() > 128 {
        return text(StatusCode::BAD_REQUEST, "");
    }
    let deadline = Instant::now() + state.config.transfer_timeout;
    {
        let mut transfers = state
            .transfers
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let now = Instant::now();
        transfers.retain(|_, deadline| *deadline > now);
        transfers.insert(transfer_id.to_string(), deadline);
    }
    tracing::info!(
        "airdrop: accepted /Ask for {} file(s) from {}",
        ask.files.len(),
        ask.sender_computer_name.as_deref().unwrap_or("unknown")
    );
    receiver_info(state)
}

fn receiver_info(state: &State) -> Response<Full<Bytes>> {
    let info = ReceiverInfo::new(&state.config.computer_name, &state.config.model_name);
    match protocol::to_binary(&info) {
        Ok(body) => binary(StatusCode::OK, body),
        Err(error) => {
            tracing::error!("airdrop: cannot encode /Discover answer: {error}");
            text(StatusCode::INTERNAL_SERVER_ERROR, "")
        }
    }
}

async fn read_metadata(
    request: Request<Incoming>,
) -> std::result::Result<Bytes, Response<Full<Bytes>>> {
    let body = Limited::new(request.into_body(), MAX_METADATA_BYTES);
    match body.collect().await {
        Ok(collected) => Ok(collected.to_bytes()),
        Err(error) => {
            tracing::debug!("airdrop: metadata body rejected: {error}");
            Err(text(StatusCode::PAYLOAD_TOO_LARGE, ""))
        }
    }
}

async fn handle_upload(request: Request<Incoming>, state: &State) -> Response<Full<Bytes>> {
    let transfer_id = request
        .headers()
        .get("TransferID")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    if transfer_id.is_empty() {
        return text(StatusCode::BAD_REQUEST, "");
    }

    let content_type = request
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    if content_type.split(';').next().unwrap_or_default().trim() != UPLOAD_CONTENT_TYPE {
        return text(StatusCode::UNSUPPORTED_MEDIA_TYPE, "");
    }

    if let Some(total) = request
        .headers()
        .get("TotalBytes")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
    {
        if total > state.config.max_upload_bytes {
            return text(StatusCode::PAYLOAD_TOO_LARGE, "");
        }
    }

    let accepted = {
        let mut transfers = state
            .transfers
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        matches!(transfers.remove(&transfer_id), Some(deadline) if deadline > Instant::now())
    };
    if !accepted {
        tracing::warn!("airdrop: /Upload for unknown transfer {transfer_id}");
        return text(StatusCode::FORBIDDEN, "");
    }

    let upload = TempPath::new(
        state
            .config
            .destination
            .join(format!(".airdrop-{}.part", Uuid::new_v4())),
    );
    if let Err(error) = write_body(request, &upload, state.config.max_upload_bytes).await {
        tracing::warn!("airdrop: cannot read /Upload body: {error}");
        return text(StatusCode::BAD_REQUEST, "");
    }

    let destination = state.config.destination.clone();
    let path = upload.path().to_path_buf();
    let max = state.config.max_upload_bytes;
    let result =
        tokio::task::spawn_blocking(move || extract_archive(&path, &destination, max)).await;
    match result {
        Ok(Ok(files)) => {
            tracing::info!(
                "airdrop: transfer {transfer_id} stored {} file(s) in {}",
                files.len(),
                state.config.destination.display()
            );
            text(StatusCode::OK, "")
        }
        Ok(Err(AirdropError::TooLarge { .. })) => text(StatusCode::PAYLOAD_TOO_LARGE, ""),
        Ok(Err(error)) => {
            tracing::warn!("airdrop: transfer {transfer_id} rejected: {error}");
            text(StatusCode::BAD_REQUEST, "")
        }
        Err(error) => {
            tracing::error!("airdrop: extraction task failed: {error}");
            text(StatusCode::INTERNAL_SERVER_ERROR, "")
        }
    }
}

async fn write_body(
    request: Request<Incoming>,
    target: &TempPath,
    limit: u64,
) -> std::io::Result<()> {
    let mut file = tokio::fs::File::create(target.path()).await?;
    let mut body = request.into_body();
    let mut written = 0u64;
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(std::io::Error::other)?;
        if let Some(data) = frame.data_ref() {
            written += data.len() as u64;
            if written > limit {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "upload exceeds the configured limit",
                ));
            }
            tokio::io::AsyncWriteExt::write_all(&mut file, data).await?;
        }
    }
    tokio::io::AsyncWriteExt::flush(&mut file).await?;
    Ok(())
}

/// Decodes the DVZip body into a CPIO archive and extracts its regular files.
fn extract_archive(dvzip_path: &Path, destination: &Path, max_bytes: u64) -> Result<Vec<PathBuf>> {
    let cpio_path = dvzip_path.with_extension("cpio");
    let _cpio_guard = TempPath::new(cpio_path.clone());
    {
        let mut input = std::fs::File::open(dvzip_path)?;
        let mut output = std::fs::File::create(&cpio_path)?;
        dvzip::decode(&mut input, &mut output, Some(max_bytes))?;
    }

    let mut created = Vec::new();
    let result = extract_entries(&cpio_path, destination, max_bytes, &mut created);
    if result.is_err() {
        for path in &created {
            let _ = std::fs::remove_file(path);
        }
    }
    result.map(|_| created)
}

fn extract_entries(
    cpio_path: &Path,
    destination: &Path,
    max_bytes: u64,
    created: &mut Vec<PathBuf>,
) -> Result<()> {
    let mut reader = cpio::Reader::new(std::fs::File::open(cpio_path)?);
    let mut members = 0usize;
    let mut total = 0u64;
    while let Some(entry) = reader.next_entry()? {
        members += 1;
        if members > MAX_MEMBERS {
            return Err(AirdropError::TooLarge {
                what: "archive member count",
                limit: MAX_MEMBERS as u64,
            });
        }
        if !entry.is_file() {
            reader.skip_data()?;
            continue;
        }
        if entry.size > max_bytes {
            return Err(AirdropError::TooLarge {
                what: "archive member",
                limit: max_bytes,
            });
        }

        // AirDrop sends flat names; dropping any directory part is both the
        // safe and the expected behaviour.
        let name = filename::sanitize_path(&entry.name, filename::Rules::Universal);
        if name.is_empty() {
            reader.skip_data()?;
            continue;
        }
        let (mut file, path) = create_unique(destination, &name)?;
        created.push(path);
        reader.copy_data(&entry, &mut file)?;
        total += entry.size;
        if total > max_bytes {
            return Err(AirdropError::TooLarge {
                what: "extracted archive",
                limit: max_bytes,
            });
        }
    }
    Ok(())
}

/// Creates `dir/name`, adding `-1`, `-2`, … before the extension when the name
/// is taken. Never overwrites an existing file.
fn create_unique(dir: &Path, name: &str) -> std::io::Result<(std::fs::File, PathBuf)> {
    let mut candidate = dir.join(name);
    for attempt in 0..1000 {
        if attempt > 0 {
            candidate = dir.join(with_suffix(name, attempt));
        }
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((file, candidate)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "too many files with the same name",
    ))
}

fn with_suffix(name: &str, attempt: u32) -> String {
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => format!("{stem}-{attempt}.{extension}"),
        _ => format!("{name}-{attempt}"),
    }
}

/// Removes a file when it goes out of scope, whether the transfer succeeded or
/// not.
fn binary(status: StatusCode, body: Vec<u8>) -> Response<Full<Bytes>> {
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "application/octet-stream")
        .body(Full::new(Bytes::from(body)))
        .expect("static response headers are valid")
}

fn text(status: StatusCode, body: &str) -> Response<Full<Bytes>> {
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "text/plain")
        .body(Full::new(Bytes::from(body.to_string())))
        .expect("static response headers are valid")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = cpio::Writer::new(Vec::new());
        for (name, data) in files {
            writer.write_file_bytes(name, data).unwrap();
        }
        let cpio = writer.finish().unwrap();
        let mut framed = Vec::new();
        dvzip::encode(&mut &cpio[..], &mut framed).unwrap();
        framed
    }

    #[test]
    fn extraction_writes_regular_files() {
        let dir = std::env::temp_dir().join(format!("airdrop-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let body = archive(&[("./a.txt", b"hello"), ("./b.bin", &[1, 2, 3])]);
        let upload = dir.join("upload.dvzip");
        std::fs::write(&upload, &body).unwrap();

        let files = extract_archive(&upload, &dir, 1024 * 1024).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"hello");
        assert_eq!(std::fs::read(dir.join("b.bin")).unwrap(), vec![1, 2, 3]);
        assert!(!dir.join("upload.cpio").exists());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn extraction_does_not_overwrite() {
        let dir = std::env::temp_dir().join(format!("airdrop-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), b"old").unwrap();
        let upload = dir.join("upload.dvzip");
        std::fs::write(&upload, archive(&[("./a.txt", b"new")])).unwrap();

        extract_archive(&upload, &dir, 1024 * 1024).unwrap();
        assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"old");
        assert_eq!(std::fs::read(dir.join("a-1.txt")).unwrap(), b"new");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_failed_extraction_leaves_nothing_behind() {
        let dir = std::env::temp_dir().join(format!("airdrop-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let upload = dir.join("upload.dvzip");

        // A valid file followed by a trailer with a broken magic: the first
        // file is written, then the archive turns out to be corrupt.
        let mut writer = cpio::Writer::new(Vec::new());
        writer.write_file_bytes("./good.txt", b"data").unwrap();
        let mut cpio = writer.finish().unwrap();
        let first = cpio.windows(6).position(|w| w == b"070701").unwrap();
        let trailer = cpio[first + 6..]
            .windows(6)
            .position(|w| w == b"070701")
            .unwrap()
            + first
            + 6;
        cpio[trailer..trailer + 6].copy_from_slice(b"BROKEN");
        let mut body = Vec::new();
        dvzip::encode(&mut &cpio[..], &mut body).unwrap();
        std::fs::write(&upload, &body).unwrap();

        assert!(extract_archive(&upload, &dir, 1024 * 1024).is_err());
        assert!(!dir.join("good.txt").exists());
        // Only the upload itself is left; the extracted file was rolled back.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_byte_limit_stops_extraction() {
        let dir = std::env::temp_dir().join(format!("airdrop-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let upload = dir.join("upload.dvzip");
        std::fs::write(&upload, archive(&[("./big.bin", &[0u8; 4096])])).unwrap();

        assert!(matches!(
            extract_archive(&upload, &dir, 1024),
            Err(AirdropError::TooLarge { .. })
        ));
        assert!(!dir.join("big.bin").exists());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn names_keep_their_extension_when_numbered() {
        assert_eq!(with_suffix("photo.jpg", 2), "photo-2.jpg");
        assert_eq!(with_suffix("README", 1), "README-1");
        assert_eq!(with_suffix(".hidden", 1), ".hidden-1");
    }
}
