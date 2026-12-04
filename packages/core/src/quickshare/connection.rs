//! Shared plumbing of the Quick Share connection: plaintext framing, the
//! endpoint handshake and the payload frames.

use crate::quickshare::crypto::{
    client_finish, client_init, client_init_message, server_finish, server_init, SecureKeys,
    SecureWriter,
};
use crate::quickshare::endpoint::{os_type_for_device, EndpointInfo};
use crate::quickshare::error::{QuickShareError, Result};
use crate::quickshare::frame::{read_frame, write_frame};
use crate::quickshare::proto::{consts, nearby, sharing};
use prost::Message;
use std::net::SocketAddr;
use tokio::io::{AsyncRead, AsyncWrite};

/// What the peer said about itself before the handshake.
#[derive(Clone, Debug)]
pub struct PeerInfo {
    pub endpoint_id: String,
    pub name: String,
    pub device_type: i32,
    pub address: Option<SocketAddr>,
}

/// The result of a completed handshake.
pub struct HandshakeOutcome {
    pub peer: PeerInfo,
    pub keys: SecureKeys,
    /// The peer's `safe_to_disconnect_version` (0 when it did not advertise
    /// the handshake). A version of 0 means the peer must be allowed to close
    /// the connection itself after the last payload; sending it a
    /// `Disconnection` first makes it treat the completed transfer as failed.
    pub peer_safe_to_disconnect: i32,
}

#[cfg(test)]
pub(crate) fn offline(frame_type: i32) -> nearby::V1Frame {
    nearby::V1Frame {
        r#type: Some(frame_type),
        ..Default::default()
    }
}

pub(crate) fn wrap(v1: nearby::V1Frame) -> nearby::OfflineFrame {
    nearby::OfflineFrame {
        version: Some(consts::VERSION_V1),
        v1: Some(v1),
    }
}

pub(crate) async fn write_plain<S>(stream: &mut S, frame: &nearby::OfflineFrame) -> Result<()>
where
    S: AsyncWrite + Unpin,
{
    write_frame(stream, &frame.encode_to_vec()).await
}

pub(crate) async fn read_plain<S>(stream: &mut S) -> Result<nearby::OfflineFrame>
where
    S: AsyncRead + Unpin,
{
    let frame = read_frame(stream).await?;
    nearby::OfflineFrame::decode(frame.as_slice())
        .map_err(|error| QuickShareError::protocol(format!("invalid offline frame: {error}")))
}

/// Reads the plaintext connection response both sides send after the
/// handshake, makes sure the peer accepted and returns the peer's
/// `safe_to_disconnect_version`.
async fn read_connection_response<S>(stream: &mut S) -> Result<i32>
where
    S: AsyncRead + Unpin,
{
    let response = read_plain(stream).await?;
    let v1 = response
        .v1
        .ok_or_else(|| QuickShareError::protocol("empty connection response"))?;
    if v1.r#type != Some(consts::FRAME_CONNECTION_RESPONSE) {
        return Err(QuickShareError::protocol(format!(
            "expected a connection response, got {:?}",
            v1.r#type
        )));
    }
    let response = v1
        .connection_response
        .ok_or_else(|| QuickShareError::protocol("empty connection response"))?;
    if response.response != Some(consts::RESPONSE_ACCEPT) {
        return Err(QuickShareError::Rejected(format!(
            "the peer answered {:?}",
            response.response
        )));
    }
    Ok(response.safe_to_disconnect_version.unwrap_or_default())
}

/// A random payload ID. Zero is avoided so it cannot be confused with an
/// unset field.
pub(crate) fn new_payload_id() -> i64 {
    loop {
        let id = rand::random::<i64>();
        if id != 0 {
            return id;
        }
    }
}

pub(crate) fn payload_frame(
    header: nearby::PayloadHeader,
    chunk: nearby::PayloadChunk,
) -> nearby::OfflineFrame {
    wrap(nearby::V1Frame {
        r#type: Some(consts::FRAME_PAYLOAD_TRANSFER),
        payload_transfer: Some(nearby::PayloadTransferFrame {
            packet_type: Some(consts::PACKET_DATA),
            payload_header: Some(header),
            payload_chunk: Some(chunk),
            control_message: None,
        }),
        ..Default::default()
    })
}

pub(crate) fn bytes_header(id: i64, total_size: i64) -> nearby::PayloadHeader {
    nearby::PayloadHeader {
        id: Some(id),
        r#type: Some(consts::PAYLOAD_BYTES),
        total_size: Some(total_size),
        is_sensitive: Some(false),
        file_name: None,
        parent_folder: None,
        last_modified_timestamp_millis: None,
    }
}

/// The body size of a payload chunk. The Android implementation sends at most
/// 512 KiB per frame.
pub const CHUNK_SIZE: usize = 512 * 1024;

/// Sends `data` as a BYTES payload under a fresh payload ID.
pub(crate) async fn send_bytes<W>(writer: &mut SecureWriter<W>, data: &[u8]) -> Result<i64>
where
    W: AsyncWrite + Unpin,
{
    let id = new_payload_id();
    send_bytes_with_id(writer, id, data).await?;
    Ok(id)
}

/// Sends `data` as the BYTES payload `id`, already announced in an
/// introduction when the caller sends content: 512 KiB chunks followed by the
/// empty last-chunk marker.
pub(crate) async fn send_bytes_with_id<W>(
    writer: &mut SecureWriter<W>,
    id: i64,
    data: &[u8],
) -> Result<()>
where
    W: AsyncWrite + Unpin,
{
    let header = bytes_header(id, data.len() as i64);
    let mut offset = 0usize;
    for chunk in data.chunks(CHUNK_SIZE) {
        writer
            .send(&payload_frame(
                header.clone(),
                nearby::PayloadChunk {
                    flags: Some(0),
                    offset: Some(offset as i64),
                    body: Some(chunk.to_vec()),
                    index: None,
                },
            ))
            .await?;
        offset += chunk.len();
    }
    writer
        .send(&payload_frame(
            header,
            nearby::PayloadChunk {
                flags: Some(consts::CHUNK_LAST),
                offset: Some(offset as i64),
                body: None,
                index: None,
            },
        ))
        .await
}

/// Sends a Quick Share setup frame (pairing, introduction, response) as a
/// BYTES payload.
pub(crate) async fn send_setup_frame<W>(
    writer: &mut SecureWriter<W>,
    frame: &sharing::Frame,
) -> Result<i64>
where
    W: AsyncWrite + Unpin,
{
    send_bytes(writer, &frame.encode_to_vec()).await
}

#[cfg(test)]
pub(crate) fn setup_frame(frame_type: i32) -> sharing::V1Frame {
    sharing::V1Frame {
        r#type: Some(frame_type),
        ..Default::default()
    }
}

pub(crate) fn wrap_setup(v1: sharing::V1Frame) -> sharing::Frame {
    sharing::Frame {
        version: Some(consts::VERSION_V1),
        v1: Some(v1),
    }
}

/// The paired-key offer both sides send right after the connection response.
/// Without a paired key the transfer always needs the user's confirmation;
/// the payload is placeholder data, as in every implementation that does not
/// support the phone-number pairing.
pub(crate) fn paired_key_encryption() -> sharing::Frame {
    wrap_setup(sharing::V1Frame {
        r#type: Some(consts::SHARE_PAIRED_KEY_ENCRYPTION),
        paired_key_encryption: Some(sharing::PairedKeyEncryptionFrame {
            signed_data: Some(rand::random::<[u8; 72]>().to_vec()),
            secret_id_hash: Some(rand::random::<[u8; 6]>().to_vec()),
            optional_signed_data: None,
            qr_code_handshake_data: None,
        }),
        ..Default::default()
    })
}

/// The answer to a paired-key offer: this implementation cannot verify a
/// paired key.
pub(crate) fn paired_key_result() -> sharing::Frame {
    wrap_setup(sharing::V1Frame {
        r#type: Some(consts::SHARE_PAIRED_KEY_RESULT),
        paired_key_result: Some(sharing::PairedKeyResultFrame {
            status: Some(consts::PAIRED_KEY_UNABLE),
            os_type: None,
        }),
        ..Default::default()
    })
}

pub(crate) fn keep_alive() -> nearby::OfflineFrame {
    wrap(nearby::V1Frame {
        r#type: Some(consts::FRAME_KEEP_ALIVE),
        keep_alive: Some(nearby::KeepAliveFrame {
            ack: Some(false),
            seq_num: None,
        }),
        ..Default::default()
    })
}

pub(crate) fn keep_alive_ack() -> nearby::OfflineFrame {
    wrap(nearby::V1Frame {
        r#type: Some(consts::FRAME_KEEP_ALIVE),
        keep_alive: Some(nearby::KeepAliveFrame {
            ack: Some(true),
            seq_num: None,
        }),
        ..Default::default()
    })
}

/// The version of the safe-to-disconnect handshake this implementation
/// advertises. A receiver that sees this value drains its payload pipeline
/// before acknowledging, so the sender can wait for the ack instead of
/// closing the socket under it.
pub(crate) const SAFE_TO_DISCONNECT_VERSION: i32 = 1;

fn disconnection_frame(request: bool, ack: bool) -> nearby::OfflineFrame {
    wrap(nearby::V1Frame {
        r#type: Some(consts::FRAME_DISCONNECTION),
        disconnection: Some(nearby::DisconnectionFrame {
            request_safe_to_disconnect: Some(request),
            ack_safe_to_disconnect: Some(ack),
        }),
        ..Default::default()
    })
}

/// A plain goodbye, used where safe-to-disconnect is not negotiated.
pub(crate) fn disconnection() -> nearby::OfflineFrame {
    disconnection_frame(false, false)
}

/// Asks the peer to finish writing in-flight payloads and acknowledge.
pub(crate) fn disconnection_request() -> nearby::OfflineFrame {
    disconnection_frame(true, false)
}

/// Answers a [`disconnection_request`] after the payload pipeline is drained.
pub(crate) fn disconnection_ack() -> nearby::OfflineFrame {
    disconnection_frame(true, true)
}

pub(crate) fn connection_response(accepted: bool, os_type: i32) -> nearby::OfflineFrame {
    wrap(nearby::V1Frame {
        r#type: Some(consts::FRAME_CONNECTION_RESPONSE),
        connection_response: Some(nearby::ConnectionResponseFrame {
            status: Some(0),
            handshake_data: None,
            response: Some(if accepted {
                consts::RESPONSE_ACCEPT
            } else {
                consts::RESPONSE_REJECT
            }),
            os_info: Some(nearby::OsInfo {
                r#type: Some(os_type),
            }),
            // Stock receivers validate these fields even for a LAN-only
            // connection. A missing bitmask and version are silently treated
            // as "this peer cannot disconnect safely" by some OEM builds.
            multiplex_socket_bitmask: Some(0),
            safe_to_disconnect_version: Some(SAFE_TO_DISCONNECT_VERSION),
            keep_alive_timeout_millis: Some(30_000),
        }),
        ..Default::default()
    })
}

/// Parses a connection request into the peer information.
pub(crate) fn peer_from_request(
    request: &nearby::ConnectionRequestFrame,
    address: Option<SocketAddr>,
) -> Result<PeerInfo> {
    let endpoint_id = request
        .endpoint_id
        .clone()
        .filter(|id| !id.is_empty())
        .ok_or_else(|| QuickShareError::protocol("the connection request has no endpoint ID"))?;
    if !request.mediums.is_empty() && !request.mediums.contains(&consts::MEDIUM_WIFI_LAN) {
        return Err(QuickShareError::protocol(format!(
            "the peer does not offer Wi-Fi LAN: {:?}",
            request.mediums
        )));
    }
    let info = request
        .endpoint_info
        .as_deref()
        .and_then(EndpointInfo::deserialize);
    let name = info
        .as_ref()
        .map(|info| info.name.clone())
        .filter(|name| !name.is_empty())
        .or_else(|| request.endpoint_name.clone())
        .unwrap_or_else(|| endpoint_id.clone());
    let device_type = info.map(|info| info.device_type).unwrap_or_default();
    Ok(PeerInfo {
        endpoint_id,
        name,
        device_type,
        address,
    })
}

/// Runs the responder side of the handshake. The connection request has
/// already been read; the server-init and the two connection responses are
/// exchanged here.
pub(crate) async fn accept_handshake<S>(
    stream: &mut S,
    request: &nearby::ConnectionRequestFrame,
    os_type: i32,
) -> Result<HandshakeOutcome>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let client_init = read_frame(stream).await?;
    let (server_init_message, server) = server_init(&client_init)?;
    write_frame(stream, &server_init_message).await?;

    let client_finish_message = read_frame(stream).await?;
    let keys = server_finish(server, &client_finish_message)?;

    // The initiator answers with its own connection response right after the
    // handshake, still in plaintext, and only then do both sides switch to the
    // encrypted channel. Reading it here keeps the response from being taken
    // for a SecureMessage.
    let peer_safe_to_disconnect = read_connection_response(stream).await?;
    let peer = peer_from_request(request, None)?;
    write_plain(stream, &connection_response(true, os_type)).await?;

    Ok(HandshakeOutcome {
        peer,
        keys,
        peer_safe_to_disconnect,
    })
}

/// Runs the initiator side of the handshake: sends the connection request,
/// the UKEY2 messages and then waits for the connection response.
pub(crate) async fn connect_handshake<S>(
    stream: &mut S,
    alias: &str,
    endpoint_id: &[u8; 4],
    device_type: i32,
    address: Option<SocketAddr>,
) -> Result<HandshakeOutcome>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let info = EndpointInfo {
        name: alias.to_string(),
        device_type,
    };
    let request = nearby::ConnectionRequestFrame {
        endpoint_id: Some(String::from_utf8_lossy(endpoint_id).to_string()),
        endpoint_name: Some(alias.to_string()),
        handshake_data: None,
        nonce: Some(rand::random()),
        mediums: vec![consts::MEDIUM_WIFI_LAN],
        endpoint_info: Some(info.serialize()),
        keep_alive_interval_millis: Some(10_000),
        keep_alive_timeout_millis: Some(30_000),
    };
    write_plain(
        stream,
        &wrap(nearby::V1Frame {
            r#type: Some(consts::FRAME_CONNECTION_REQUEST),
            connection_request: Some(request),
            ..Default::default()
        }),
    )
    .await?;

    let handshake = client_init();
    write_frame(stream, client_init_message(&handshake)).await?;

    let server_init_message = read_frame(stream).await?;
    let (client_finish_message, keys) = client_finish(handshake, &server_init_message)?;
    write_frame(stream, &client_finish_message).await?;

    // The initiator sends its own connection response before the responder
    // answers; the pair completes the plaintext part of the connection.
    write_plain(
        stream,
        &connection_response(true, os_type_for_device(device_type)),
    )
    .await?;
    let peer_safe_to_disconnect = read_connection_response(stream).await?;

    Ok(HandshakeOutcome {
        peer: PeerInfo {
            endpoint_id: String::new(),
            name: String::new(),
            device_type: 0,
            address,
        },
        keys,
        peer_safe_to_disconnect,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::duplex;

    #[tokio::test]
    async fn handshakes_complete_over_a_stream() {
        let (mut client, mut server) = duplex(64 * 1024);

        let server_task = tokio::spawn(async move {
            let request = read_plain(&mut server).await.unwrap();
            assert_eq!(
                request.v1.as_ref().unwrap().r#type,
                Some(consts::FRAME_CONNECTION_REQUEST)
            );
            let request = request.v1.unwrap().connection_request.unwrap();
            accept_handshake(&mut server, &request, consts::OS_LINUX)
                .await
                .unwrap()
        });

        let client = connect_handshake(&mut client, "Laptop", b"aB3x", consts::DEVICE_LAPTOP, None)
            .await
            .unwrap();
        let server = server_task.await.unwrap();

        assert_eq!(client.keys.auth_key, server.keys.auth_key);
        assert_eq!(server.peer.name, "Laptop");
        assert_eq!(server.peer.device_type, consts::DEVICE_LAPTOP);
        // The handshake must carry the safe-to-disconnect version in both
        // directions: a missing value reads as 0, which makes the sender wait
        // for the receiver to close and hides a failed finalize.
        assert_eq!(client.peer_safe_to_disconnect, SAFE_TO_DISCONNECT_VERSION);
        assert_eq!(server.peer_safe_to_disconnect, SAFE_TO_DISCONNECT_VERSION);
    }

    #[test]
    fn disconnection_frames_carry_the_request_and_ack() {
        let request = disconnection_request().v1.unwrap().disconnection.unwrap();
        assert_eq!(request.request_safe_to_disconnect, Some(true));
        assert_eq!(request.ack_safe_to_disconnect, Some(false));

        let ack = disconnection_ack().v1.unwrap().disconnection.unwrap();
        assert_eq!(ack.request_safe_to_disconnect, Some(true));
        assert_eq!(ack.ack_safe_to_disconnect, Some(true));

        let plain = disconnection().v1.unwrap().disconnection.unwrap();
        assert_eq!(plain.request_safe_to_disconnect, Some(false));
        assert_eq!(plain.ack_safe_to_disconnect, Some(false));
    }

    #[test]
    fn connection_response_advertises_the_fields_oem_receivers_check() {
        let response = connection_response(true, consts::OS_LINUX)
            .v1
            .unwrap()
            .connection_response
            .unwrap();
        assert_eq!(response.response, Some(consts::RESPONSE_ACCEPT));
        assert_eq!(response.multiplex_socket_bitmask, Some(0));
        assert_eq!(
            response.safe_to_disconnect_version,
            Some(SAFE_TO_DISCONNECT_VERSION)
        );
    }
}
