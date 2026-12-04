//! The AirDrop sender: `/Discover`, `/Ask` and `/Upload` over TLS.
//!
//! sharingd closes its `/Discover` handler right after answering, so the
//! transfer uses a fresh connection: one for discovery, then one for the
//! `/Ask` and `/Upload` pair. The upload body is built in a temporary file and
//! streamed, so a multi-gigabyte video does not have to fit in memory.

use crate::airdrop::cpio;
use crate::airdrop::dvzip;
use crate::airdrop::error::{AirdropError, Result};
use crate::airdrop::protocol::{
    self, AskFile, AskRequest, DiscoverRequest, ReceiverInfo, TransferId, TransferType, BUNDLE_ID,
    DEVICE_SUPPORT_FLAGS,
};
use crate::airdrop::temp::TempPath;
use crate::airdrop::tls::{self, Identity};
use futures_util::TryStreamExt;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Full, Limited, StreamBody};
use hyper::body::{Bytes, Frame, Incoming};
use hyper::client::conn::http1::SendRequest;
use hyper::header::{ACCEPT, CONTENT_TYPE, USER_AGENT};
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use rustls::pki_types::ServerName;
use std::error::Error;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use uuid::Uuid;

const MAX_METADATA_BYTES: usize = 1024 * 1024;
const USER_AGENT_VALUE: &str = "AirDrop/1.0";

type ClientBody = BoxBody<Bytes, Box<dyn Error + Send + Sync>>;

/// Sends files to one AirDrop receiver.
pub struct Client {
    tls: Arc<rustls::ClientConfig>,
    sender_name: String,
    sender_model: String,
    timeout: Duration,
}

impl Client {
    /// Creates a client. The identity is presented to the receiver; `None`
    /// works in "everyone" mode but some receivers expect a certificate.
    pub fn new(identity: Option<Identity>) -> Result<Self> {
        Ok(Self {
            tls: tls::client_config(identity.as_ref())?,
            sender_name: "Linux".to_string(),
            sender_model: "Linux".to_string(),
            timeout: Duration::from_secs(30),
        })
    }

    /// The name the receiver shows when it asks the user to accept.
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.sender_name = name.into();
        self
    }

    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        self.sender_model = model.into();
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Asks the receiver who it is. This is also a reachability check: it is
    /// the first request a transfer makes.
    pub async fn discover(&self, address: SocketAddr) -> Result<ReceiverInfo> {
        let (mut sender, connection) = self.connect(address).await?;
        let body = protocol::to_binary(&DiscoverRequest {
            device_support_flags: Some(DEVICE_SUPPORT_FLAGS),
            sender_record_data: None,
        })?;
        let response = self
            .post(
                &mut sender,
                "/Discover",
                &[(CONTENT_TYPE.as_str(), "application/octet-stream")],
                full_body(body),
            )
            .await?;
        let status = response.status();
        let body = collect_metadata(response).await?;
        connection.abort();
        if status != StatusCode::OK {
            return Err(AirdropError::Status {
                status: status.as_u16(),
                path: "/Discover",
            });
        }
        protocol::from_binary(&body)
    }

    /// Proposes `files` and uploads them if the receiver accepts. Returns the
    /// transfer ID, which the receiver also uses to match the upload.
    pub async fn send(&self, address: SocketAddr, files: &[PathBuf]) -> Result<String> {
        if files.is_empty() {
            return Err(AirdropError::Malformed {
                what: "transfer",
                reason: "no files were selected",
            });
        }
        let mut entries = Vec::with_capacity(files.len());
        let mut total = 0u64;
        for path in files {
            let metadata = std::fs::metadata(path)?;
            if !metadata.is_file() {
                return Err(AirdropError::Malformed {
                    what: "transfer",
                    reason: "only regular files can be sent",
                });
            }
            let name =
                path.file_name()
                    .and_then(|name| name.to_str())
                    .ok_or(AirdropError::Malformed {
                        what: "transfer",
                        reason: "a file name is not valid UTF-8",
                    })?;
            entries.push(AskFile::from_name(name, metadata.len()));
            total += metadata.len();
        }

        let transfer_id = Uuid::new_v4().to_string().to_uppercase();
        let ask = AskRequest {
            transfer_id: Some(TransferId {
                id: transfer_id.clone(),
            }),
            transfer_type: Some(TransferType::files()),
            sender_id: Some(Uuid::new_v4().to_string()),
            bundle_id: Some(BUNDLE_ID.to_string()),
            sender_computer_name: Some(self.sender_name.clone()),
            sender_model_name: Some(self.sender_model.clone()),
            items: Vec::new(),
            files: entries,
            convert_media_formats: Some(false),
            ..AskRequest::default()
        };

        let (mut sender, connection) = self.connect(address).await?;
        let response = self
            .post(
                &mut sender,
                "/Ask",
                &[(CONTENT_TYPE.as_str(), "application/octet-stream")],
                full_body(protocol::to_binary(&ask)?),
            )
            .await?;
        let status = response.status();
        if status == StatusCode::FORBIDDEN {
            connection.abort();
            return Err(AirdropError::Refused);
        }
        if status != StatusCode::OK {
            connection.abort();
            return Err(AirdropError::Status {
                status: status.as_u16(),
                path: "/Ask",
            });
        }

        let files = files.to_vec();
        let archive = tokio::task::spawn_blocking(move || build_archive(&files))
            .await
            .map_err(|error| AirdropError::Http(error.to_string()))??;
        let body = file_body(archive.path().to_path_buf()).await?;
        let response = self
            .post(
                &mut sender,
                "/Upload",
                &[
                    (CONTENT_TYPE.as_str(), "application/x-dvzip"),
                    ("TransferID", &transfer_id),
                    ("TotalBytes", &total.to_string()),
                ],
                body,
            )
            .await?;
        let status = response.status();
        connection.abort();
        if status != StatusCode::OK {
            return Err(AirdropError::Status {
                status: status.as_u16(),
                path: "/Upload",
            });
        }
        Ok(transfer_id)
    }

    async fn connect(
        &self,
        address: SocketAddr,
    ) -> Result<(SendRequest<ClientBody>, tokio::task::JoinHandle<()>)> {
        let stream = tokio::time::timeout(self.timeout, TcpStream::connect(address))
            .await
            .map_err(|_| timeout())??;
        stream.set_nodelay(true)?;
        let connector = TlsConnector::from(self.tls.clone());
        let name = ServerName::IpAddress(address.ip().into());
        let stream = tokio::time::timeout(self.timeout, connector.connect(name, stream))
            .await
            .map_err(|_| timeout())??;
        let (sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
            .await
            .map_err(|error| AirdropError::Http(error.to_string()))?;
        let task = tokio::spawn(async move {
            let _ = connection.await;
        });
        Ok((sender, task))
    }

    async fn post(
        &self,
        sender: &mut SendRequest<ClientBody>,
        path: &'static str,
        headers: &[(&str, &str)],
        body: ClientBody,
    ) -> Result<Response<Incoming>> {
        let mut builder = Request::post(path)
            .header(USER_AGENT, USER_AGENT_VALUE)
            .header(ACCEPT, "*/*");
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let request = builder
            .body(body)
            .map_err(|error| AirdropError::Http(error.to_string()))?;
        match tokio::time::timeout(self.timeout, sender.send_request(request)).await {
            Ok(Ok(response)) => Ok(response),
            Ok(Err(error)) => Err(AirdropError::Http(error.to_string())),
            Err(_) => Err(timeout()),
        }
    }
}

async fn collect_metadata(response: Response<Incoming>) -> Result<Vec<u8>> {
    let body = Limited::new(response.into_body(), MAX_METADATA_BYTES);
    match body.collect().await {
        Ok(collected) => Ok(collected.to_bytes().to_vec()),
        Err(error) => Err(AirdropError::Http(error.to_string())),
    }
}

fn full_body(body: Vec<u8>) -> ClientBody {
    Full::new(Bytes::from(body))
        .map_err(|never| -> Box<dyn Error + Send + Sync> { match never {} })
        .boxed()
}

async fn file_body(path: PathBuf) -> Result<ClientBody> {
    let file = tokio::fs::File::open(path).await?;
    let stream = futures_util::stream::try_unfold(file, |mut file| async move {
        let mut buffer = vec![0u8; 64 * 1024];
        let read = tokio::io::AsyncReadExt::read(&mut file, &mut buffer).await?;
        if read == 0 {
            Ok::<_, std::io::Error>(None)
        } else {
            buffer.truncate(read);
            Ok(Some((Bytes::from(buffer), file)))
        }
    });
    let stream = stream.map_ok(Frame::data);
    Ok(BodyExt::map_err(StreamBody::new(stream), |error| {
        Box::new(error) as Box<dyn Error + Send + Sync>
    })
    .boxed())
}

/// Writes the CPIO archive and then the DVZip framing into two temporary
/// files. The CPIO file is dropped when this returns; the DVZip file is what
/// the caller streams.
fn build_archive(files: &[PathBuf]) -> Result<TempPath> {
    let cpio_path = std::env::temp_dir().join(format!("airdrop-{}.cpio", Uuid::new_v4()));
    let cpio_temp = TempPath::new(cpio_path);
    {
        let mut writer = cpio::Writer::new(std::fs::File::create(cpio_temp.path())?);
        for path in files {
            let name =
                path.file_name()
                    .and_then(|name| name.to_str())
                    .ok_or(AirdropError::Malformed {
                        what: "transfer",
                        reason: "a file name is not valid UTF-8",
                    })?;
            let mut file = std::fs::File::open(path)?;
            let size = file.metadata()?.len();
            writer.write_file(&format!("./{name}"), size, &mut file)?;
        }
        writer.finish()?;
    }

    let dvzip_path = std::env::temp_dir().join(format!("airdrop-{}.dvzip", Uuid::new_v4()));
    let dvzip_temp = TempPath::new(dvzip_path);
    {
        let mut input = std::fs::File::open(cpio_temp.path())?;
        let mut output = std::fs::File::create(dvzip_temp.path())?;
        dvzip::encode(&mut input, &mut output)?;
    }
    Ok(dvzip_temp)
}

fn timeout() -> AirdropError {
    AirdropError::Io(std::io::Error::new(
        std::io::ErrorKind::TimedOut,
        "the AirDrop peer did not answer in time",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::airdrop::server::{Server, ServerConfig};

    fn temp_dir() -> PathBuf {
        let path = std::env::temp_dir().join(format!("airdrop-client-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[tokio::test]
    async fn discovers_and_sends_files() {
        let destination = temp_dir();
        let source = temp_dir();
        std::fs::write(source.join("hello.txt"), b"hello air drop").unwrap();
        std::fs::write(source.join("data.bin"), vec![7u8; 100_000]).unwrap();

        let mut config = ServerConfig::new(
            "127.0.0.1:0".parse().unwrap(),
            &destination,
            Identity::generate("Receiver").unwrap(),
        );
        config.computer_name = "Receiver".to_string();
        let server = Server::start(config).await.unwrap();

        let client = Client::new(Some(Identity::generate("Sender").unwrap()))
            .unwrap()
            .with_name("Sender");
        let info = client.discover(server.local_addr()).await.unwrap();
        assert_eq!(info.computer_name, "Receiver");

        client
            .send(
                server.local_addr(),
                &[source.join("hello.txt"), source.join("data.bin")],
            )
            .await
            .unwrap();

        assert_eq!(
            std::fs::read(destination.join("hello.txt")).unwrap(),
            b"hello air drop"
        );
        assert_eq!(
            std::fs::read(destination.join("data.bin")).unwrap(),
            vec![7u8; 100_000]
        );

        server.shutdown().await;
        std::fs::remove_dir_all(&destination).unwrap();
        std::fs::remove_dir_all(&source).unwrap();
    }

    #[tokio::test]
    async fn a_refused_ask_is_reported() {
        let destination = temp_dir();
        let source = temp_dir();
        std::fs::write(source.join("no.txt"), b"nope").unwrap();

        let mut config = ServerConfig::new(
            "127.0.0.1:0".parse().unwrap(),
            &destination,
            Identity::generate("Receiver").unwrap(),
        );
        config.on_ask = Some(Arc::new(|_| Box::pin(async { false })));
        let server = Server::start(config).await.unwrap();

        let client = Client::new(Some(Identity::generate("Sender").unwrap())).unwrap();
        let result = client
            .send(server.local_addr(), &[source.join("no.txt")])
            .await;
        assert!(matches!(result, Err(AirdropError::Refused)));
        assert!(!destination.join("no.txt").exists());

        server.shutdown().await;
        std::fs::remove_dir_all(&destination).unwrap();
        std::fs::remove_dir_all(&source).unwrap();
    }
}
