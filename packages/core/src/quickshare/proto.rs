//! Wire messages of the Quick Share (Nearby Share) LAN protocol.
//!
//! Hand-written from the canonical protos in `google/nearby` (Apache-2.0) and
//! `google/ukey2` (Apache-2.0), trimmed to the fields the LAN flow uses.
//! Unknown fields are skipped by prost, so messages that carry more than what
//! is modelled here still decode.
//!
//! Enum fields are plain `i32` rather than generated enums: the protocol has
//! open-ended enums and an unknown value must not fail decoding. The named
//! constants live in [`consts`].

/// Named values of the protocol enums used below.
pub mod consts {
    // nearby.connections V1Frame.FrameType
    pub const FRAME_CONNECTION_REQUEST: i32 = 1;
    pub const FRAME_CONNECTION_RESPONSE: i32 = 2;
    pub const FRAME_PAYLOAD_TRANSFER: i32 = 3;
    pub const FRAME_KEEP_ALIVE: i32 = 5;
    pub const FRAME_DISCONNECTION: i32 = 6;

    // nearby.connections ConnectionRequestFrame.Medium
    pub const MEDIUM_WIFI_LAN: i32 = 5;

    // nearby.connections ConnectionResponseFrame.ResponseStatus
    pub const RESPONSE_ACCEPT: i32 = 1;
    pub const RESPONSE_REJECT: i32 = 2;

    // nearby.connections PayloadTransferFrame.PacketType
    pub const PACKET_DATA: i32 = 1;

    // nearby.connections PayloadTransferFrame.PayloadHeader.PayloadType
    pub const PAYLOAD_BYTES: i32 = 1;
    pub const PAYLOAD_FILE: i32 = 2;

    // The last chunk of a payload carries this flag.
    pub const CHUNK_LAST: i32 = 1;

    // nearby.connections OsInfo.OsType
    pub const OS_ANDROID: i32 = 1;
    pub const OS_WINDOWS: i32 = 3;
    pub const OS_APPLE: i32 = 4;
    pub const OS_LINUX: i32 = 100;

    // sharing.nearby Frame.Version
    pub const VERSION_V1: i32 = 1;

    // sharing.nearby V1Frame.FrameType
    pub const SHARE_INTRODUCTION: i32 = 1;
    pub const SHARE_RESPONSE: i32 = 2;
    pub const SHARE_PAIRED_KEY_ENCRYPTION: i32 = 3;
    pub const SHARE_PAIRED_KEY_RESULT: i32 = 4;
    pub const SHARE_CANCEL: i32 = 6;

    // sharing.nearby IntroductionFrame.SharingUseCase
    pub const SHARE_USE_CASE_NEARBY_SHARE: i32 = 1;

    // sharing.nearby ConnectionResponseFrame.Status
    pub const SHARE_STATUS_ACCEPT: i32 = 1;
    pub const SHARE_STATUS_REJECT: i32 = 2;
    pub const SHARE_STATUS_NOT_ENOUGH_SPACE: i32 = 3;
    pub const SHARE_STATUS_UNSUPPORTED_TYPE: i32 = 4;
    pub const SHARE_STATUS_TIMED_OUT: i32 = 5;

    // sharing.nearby PairedKeyResultFrame.Status
    pub const PAIRED_KEY_UNABLE: i32 = 3;

    // location.nearby.proto.sharing.DeviceType
    pub const DEVICE_PHONE: i32 = 1;
    pub const DEVICE_TABLET: i32 = 2;
    pub const DEVICE_LAPTOP: i32 = 3;

    // location.nearby.proto.sharing.FileMetadata.Type
    pub const FILE_DOCUMENT: i32 = 5;

    // security.securemessage
    pub const SIG_HMAC_SHA256: i32 = 1;
    pub const ENC_AES_256_CBC: i32 = 2;
    pub const PUBLIC_KEY_EC_P256: i32 = 1;

    // securegcm.Ukey2Message.Type
    pub const UKEY_ALERT: i32 = 1;
    pub const UKEY_CLIENT_INIT: i32 = 2;
    pub const UKEY_SERVER_INIT: i32 = 3;
    pub const UKEY_CLIENT_FINISH: i32 = 4;

    // securegcm.Ukey2HandshakeCipher
    pub const UKEY_CIPHER_P256_SHA512: i32 = 100;

    // securegcm.GcmMetadata.Type
    pub const GCM_DEVICE_TO_DEVICE_MESSAGE: i32 = 13;
}

/// Messages of the Nearby Connections layer (`nearby.connections`).
pub mod nearby {
    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct OfflineFrame {
        #[prost(int32, optional, tag = "1")]
        pub version: Option<i32>,
        #[prost(message, optional, tag = "2")]
        pub v1: Option<V1Frame>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct V1Frame {
        #[prost(int32, optional, tag = "1")]
        pub r#type: Option<i32>,
        #[prost(message, optional, tag = "2")]
        pub connection_request: Option<ConnectionRequestFrame>,
        #[prost(message, optional, tag = "3")]
        pub connection_response: Option<ConnectionResponseFrame>,
        #[prost(message, optional, tag = "4")]
        pub payload_transfer: Option<PayloadTransferFrame>,
        #[prost(message, optional, tag = "6")]
        pub keep_alive: Option<KeepAliveFrame>,
        #[prost(message, optional, tag = "7")]
        pub disconnection: Option<DisconnectionFrame>,
        #[prost(message, optional, tag = "8")]
        pub paired_key_encryption: Option<PairedKeyEncryptionFrame>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct ConnectionRequestFrame {
        #[prost(string, optional, tag = "1")]
        pub endpoint_id: Option<String>,
        #[prost(string, optional, tag = "2")]
        pub endpoint_name: Option<String>,
        #[prost(bytes = "vec", optional, tag = "3")]
        pub handshake_data: Option<Vec<u8>>,
        #[prost(int32, optional, tag = "4")]
        pub nonce: Option<i32>,
        #[prost(int32, repeated, packed = "false", tag = "5")]
        pub mediums: Vec<i32>,
        #[prost(bytes = "vec", optional, tag = "6")]
        pub endpoint_info: Option<Vec<u8>>,
        #[prost(int32, optional, tag = "8")]
        pub keep_alive_interval_millis: Option<i32>,
        #[prost(int32, optional, tag = "9")]
        pub keep_alive_timeout_millis: Option<i32>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct ConnectionResponseFrame {
        #[prost(int32, optional, tag = "1")]
        pub status: Option<i32>,
        #[prost(bytes = "vec", optional, tag = "2")]
        pub handshake_data: Option<Vec<u8>>,
        #[prost(int32, optional, tag = "3")]
        pub response: Option<i32>,
        #[prost(message, optional, tag = "4")]
        pub os_info: Option<OsInfo>,
        /// Declares that no medium supports multiplexing. Stock receivers
        /// expect the field to be present even when the value is zero.
        #[prost(int32, optional, tag = "5")]
        pub multiplex_socket_bitmask: Option<i32>,
        /// 0 disables the safe-to-disconnect handshake, 1 enables it.
        #[prost(int32, optional, tag = "7")]
        pub safe_to_disconnect_version: Option<i32>,
        #[prost(int32, optional, tag = "9")]
        pub keep_alive_timeout_millis: Option<i32>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct OsInfo {
        #[prost(int32, optional, tag = "1")]
        pub r#type: Option<i32>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct PayloadTransferFrame {
        #[prost(int32, optional, tag = "1")]
        pub packet_type: Option<i32>,
        #[prost(message, optional, tag = "2")]
        pub payload_header: Option<PayloadHeader>,
        #[prost(message, optional, tag = "3")]
        pub payload_chunk: Option<PayloadChunk>,
        #[prost(message, optional, tag = "4")]
        pub control_message: Option<ControlMessage>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct PayloadHeader {
        #[prost(int64, optional, tag = "1")]
        pub id: Option<i64>,
        #[prost(int32, optional, tag = "2")]
        pub r#type: Option<i32>,
        #[prost(int64, optional, tag = "3")]
        pub total_size: Option<i64>,
        #[prost(bool, optional, tag = "4")]
        pub is_sensitive: Option<bool>,
        #[prost(string, optional, tag = "5")]
        pub file_name: Option<String>,
        #[prost(string, optional, tag = "6")]
        pub parent_folder: Option<String>,
        #[prost(int64, optional, tag = "7")]
        pub last_modified_timestamp_millis: Option<i64>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct PayloadChunk {
        #[prost(int32, optional, tag = "1")]
        pub flags: Option<i32>,
        #[prost(int64, optional, tag = "2")]
        pub offset: Option<i64>,
        #[prost(bytes = "vec", optional, tag = "3")]
        pub body: Option<Vec<u8>>,
        #[prost(int32, optional, tag = "4")]
        pub index: Option<i32>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct ControlMessage {
        #[prost(int32, optional, tag = "1")]
        pub event: Option<i32>,
        #[prost(int64, optional, tag = "2")]
        pub offset: Option<i64>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct KeepAliveFrame {
        #[prost(bool, optional, tag = "1")]
        pub ack: Option<bool>,
        #[prost(uint32, optional, tag = "2")]
        pub seq_num: Option<u32>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct DisconnectionFrame {
        #[prost(bool, optional, tag = "1")]
        pub request_safe_to_disconnect: Option<bool>,
        #[prost(bool, optional, tag = "2")]
        pub ack_safe_to_disconnect: Option<bool>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct PairedKeyEncryptionFrame {
        #[prost(bytes = "vec", optional, tag = "1")]
        pub signed_data: Option<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct BandwidthUpgradeNegotiationFrame {
        #[prost(int32, optional, tag = "1")]
        pub event_type: Option<i32>,
    }
}

/// Messages of the Quick Share layer (`sharing.nearby`).
pub mod sharing {
    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct Frame {
        #[prost(int32, optional, tag = "1")]
        pub version: Option<i32>,
        #[prost(message, optional, tag = "2")]
        pub v1: Option<V1Frame>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct V1Frame {
        #[prost(int32, optional, tag = "1")]
        pub r#type: Option<i32>,
        #[prost(message, optional, tag = "2")]
        pub introduction: Option<IntroductionFrame>,
        #[prost(message, optional, tag = "3")]
        pub connection_response: Option<ConnectionResponseFrame>,
        #[prost(message, optional, tag = "4")]
        pub paired_key_encryption: Option<PairedKeyEncryptionFrame>,
        #[prost(message, optional, tag = "5")]
        pub paired_key_result: Option<PairedKeyResultFrame>,
        #[prost(message, optional, tag = "7")]
        pub progress_update: Option<ProgressUpdateFrame>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct IntroductionFrame {
        #[prost(message, repeated, tag = "1")]
        pub file_metadata: Vec<FileMetadata>,
        #[prost(message, repeated, tag = "2")]
        pub text_metadata: Vec<TextMetadata>,
        #[prost(string, optional, tag = "3")]
        pub required_package: Option<String>,
        #[prost(message, repeated, tag = "4")]
        pub wifi_credentials_metadata: Vec<WifiCredentialsMetadata>,
        #[prost(message, repeated, tag = "5")]
        pub app_metadata: Vec<AppMetadata>,
        #[prost(bool, optional, tag = "6")]
        pub start_transfer: Option<bool>,
        #[prost(message, repeated, tag = "7")]
        pub stream_metadata: Vec<StreamMetadata>,
        #[prost(int32, optional, tag = "8")]
        pub use_case: Option<i32>,
        #[prost(int64, repeated, packed = "false", tag = "9")]
        pub preview_payload_ids: Vec<i64>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct FileMetadata {
        #[prost(string, optional, tag = "1")]
        pub name: Option<String>,
        #[prost(int32, optional, tag = "2")]
        pub r#type: Option<i32>,
        #[prost(int64, optional, tag = "3")]
        pub payload_id: Option<i64>,
        #[prost(int64, optional, tag = "4")]
        pub size: Option<i64>,
        #[prost(string, optional, tag = "5")]
        pub mime_type: Option<String>,
        #[prost(int64, optional, tag = "6")]
        pub id: Option<i64>,
        #[prost(string, optional, tag = "7")]
        pub parent_folder: Option<String>,
        #[prost(int64, optional, tag = "8")]
        pub attachment_hash: Option<i64>,
        #[prost(bool, optional, tag = "9")]
        pub is_sensitive_content: Option<bool>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct TextMetadata {
        #[prost(string, optional, tag = "2")]
        pub text_title: Option<String>,
        #[prost(int32, optional, tag = "3")]
        pub r#type: Option<i32>,
        #[prost(int64, optional, tag = "4")]
        pub payload_id: Option<i64>,
        #[prost(int64, optional, tag = "5")]
        pub size: Option<i64>,
        #[prost(int64, optional, tag = "6")]
        pub id: Option<i64>,
        #[prost(bool, optional, tag = "7")]
        pub is_sensitive_text: Option<bool>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct WifiCredentialsMetadata {
        #[prost(string, optional, tag = "2")]
        pub ssid: Option<String>,
        #[prost(int32, optional, tag = "3")]
        pub security_type: Option<i32>,
        #[prost(int64, optional, tag = "4")]
        pub payload_id: Option<i64>,
        #[prost(int64, optional, tag = "5")]
        pub id: Option<i64>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct AppMetadata {
        #[prost(string, optional, tag = "1")]
        pub app_name: Option<String>,
        #[prost(int64, optional, tag = "2")]
        pub size: Option<i64>,
        #[prost(int64, repeated, packed = "false", tag = "3")]
        pub payload_id: Vec<i64>,
        #[prost(int64, optional, tag = "4")]
        pub id: Option<i64>,
        #[prost(string, repeated, tag = "5")]
        pub file_name: Vec<String>,
        #[prost(int64, repeated, packed = "false", tag = "6")]
        pub file_size: Vec<i64>,
        #[prost(string, optional, tag = "7")]
        pub package_name: Option<String>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct StreamMetadata {
        #[prost(string, optional, tag = "1")]
        pub description: Option<String>,
        #[prost(string, optional, tag = "2")]
        pub package_name: Option<String>,
        #[prost(int64, optional, tag = "3")]
        pub payload_id: Option<i64>,
        #[prost(string, optional, tag = "4")]
        pub attributed_app_name: Option<String>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct ConnectionResponseFrame {
        #[prost(int32, optional, tag = "1")]
        pub status: Option<i32>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct PairedKeyEncryptionFrame {
        #[prost(bytes = "vec", optional, tag = "1")]
        pub signed_data: Option<Vec<u8>>,
        #[prost(bytes = "vec", optional, tag = "2")]
        pub secret_id_hash: Option<Vec<u8>>,
        #[prost(bytes = "vec", optional, tag = "3")]
        pub optional_signed_data: Option<Vec<u8>>,
        #[prost(bytes = "vec", optional, tag = "4")]
        pub qr_code_handshake_data: Option<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct PairedKeyResultFrame {
        #[prost(int32, optional, tag = "1")]
        pub status: Option<i32>,
        #[prost(int32, optional, tag = "2")]
        pub os_type: Option<i32>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct ProgressUpdateFrame {
        #[prost(float, optional, tag = "1")]
        pub progress: Option<f32>,
        #[prost(bool, optional, tag = "2")]
        pub start_transfer: Option<bool>,
    }
}

/// UKEY2 handshake messages (`securegcm`).
pub mod ukey2 {
    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct Ukey2Message {
        #[prost(int32, optional, tag = "1")]
        pub message_type: Option<i32>,
        #[prost(bytes = "vec", optional, tag = "2")]
        pub message_data: Option<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct Ukey2ClientInit {
        #[prost(int32, optional, tag = "1")]
        pub version: Option<i32>,
        #[prost(bytes = "vec", optional, tag = "2")]
        pub random: Option<Vec<u8>>,
        #[prost(message, repeated, tag = "3")]
        pub cipher_commitments: Vec<CipherCommitment>,
        #[prost(string, optional, tag = "4")]
        pub next_protocol: Option<String>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct CipherCommitment {
        #[prost(int32, optional, tag = "1")]
        pub handshake_cipher: Option<i32>,
        #[prost(bytes = "vec", optional, tag = "2")]
        pub commitment: Option<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct Ukey2ServerInit {
        #[prost(int32, optional, tag = "1")]
        pub version: Option<i32>,
        #[prost(bytes = "vec", optional, tag = "2")]
        pub random: Option<Vec<u8>>,
        #[prost(int32, optional, tag = "3")]
        pub handshake_cipher: Option<i32>,
        #[prost(bytes = "vec", optional, tag = "4")]
        pub public_key: Option<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct Ukey2ClientFinished {
        #[prost(bytes = "vec", optional, tag = "1")]
        pub public_key: Option<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct Ukey2Alert {
        #[prost(int32, optional, tag = "1")]
        pub r#type: Option<i32>,
        #[prost(string, optional, tag = "2")]
        pub error_message: Option<String>,
    }
}

/// SecureMessage envelope (`securemessage`).
pub mod securemessage {
    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct SecureMessage {
        #[prost(bytes = "vec", optional, tag = "1")]
        pub header_and_body: Option<Vec<u8>>,
        #[prost(bytes = "vec", optional, tag = "2")]
        pub signature: Option<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct HeaderAndBody {
        #[prost(message, optional, tag = "1")]
        pub header: Option<Header>,
        #[prost(bytes = "vec", optional, tag = "2")]
        pub body: Option<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct Header {
        #[prost(int32, optional, tag = "1")]
        pub signature_scheme: Option<i32>,
        #[prost(int32, optional, tag = "2")]
        pub encryption_scheme: Option<i32>,
        #[prost(bytes = "vec", optional, tag = "3")]
        pub verification_key_id: Option<Vec<u8>>,
        #[prost(bytes = "vec", optional, tag = "4")]
        pub decryption_key_id: Option<Vec<u8>>,
        #[prost(bytes = "vec", optional, tag = "5")]
        pub iv: Option<Vec<u8>>,
        #[prost(bytes = "vec", optional, tag = "6")]
        pub public_metadata: Option<Vec<u8>>,
        #[prost(uint32, optional, tag = "7")]
        pub associated_data_length: Option<u32>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct GcmMetadata {
        #[prost(int32, optional, tag = "1")]
        pub r#type: Option<i32>,
        #[prost(int32, optional, tag = "2")]
        pub version: Option<i32>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct EcP256PublicKey {
        #[prost(bytes = "vec", optional, tag = "1")]
        pub x: Option<Vec<u8>>,
        #[prost(bytes = "vec", optional, tag = "2")]
        pub y: Option<Vec<u8>>,
    }

    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct GenericPublicKey {
        #[prost(int32, optional, tag = "1")]
        pub r#type: Option<i32>,
        #[prost(message, optional, tag = "2")]
        pub ec_p256_public_key: Option<EcP256PublicKey>,
    }
}

/// Device-to-device payload carried inside a SecureMessage.
pub mod d2d {
    #[derive(Clone, PartialEq, ::prost::Message)]
    pub struct DeviceToDeviceMessage {
        #[prost(bytes = "vec", optional, tag = "1")]
        pub message: Option<Vec<u8>>,
        #[prost(int32, optional, tag = "2")]
        pub sequence_number: Option<i32>,
    }
}
