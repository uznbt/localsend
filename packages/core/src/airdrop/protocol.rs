//! The AirDrop application protocol: property lists, endpoints and flags.
//!
//! AirDrop's HTTPS API is not documented, but the shape is stable across
//! Apple's releases: binary property lists on `/Discover` and `/Ask`, and a
//! DVZip body on `/Upload`. The field names below are the ones sharingd
//! reads; unknown keys are ignored so a newer sender still works.

use crate::airdrop::error::{AirdropError, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The mDNS service AirDrop receivers advertise.
pub const SERVICE_TYPE: &str = "_airdrop._tcp.local.";
/// The port sharingd listens on.
pub const PORT: u16 = 8771;
/// The bundle identifier a Finder transfer carries.
pub const BUNDLE_ID: &str = "com.apple.finder";
/// The value of `ReceiverMediaCapabilities`: version 1, no codecs, so the
/// sender converts HEIF and HEVC to formats every receiver can open.
pub const MEDIA_CAPABILITIES: &[u8] = br#"{"Version": 1}"#;
/// What a Mac puts in `DeviceSupportFlags` on `/Discover`.
pub const DEVICE_SUPPORT_FLAGS: i64 = 111_611;

/// Bits of the `flags` TXT record. A sender skips a receiver that supports
/// neither pipelining nor mixed types.
pub mod flags {
    pub const URL: u32 = 0x01;
    pub const DVZIP: u32 = 0x02;
    pub const PIPELINING: u32 = 0x04;
    pub const MIXED_TYPES: u32 = 0x08;
    pub const IRIS: u32 = 0x40;
    /// The receiver answers `/Discover`.
    pub const DISCOVER: u32 = 0x80;
    pub const ASSET_BUNDLE: u32 = 0x200;

    /// What this implementation advertises: it takes URLs and mixed types,
    /// answers `/Discover` and does not pipeline.
    pub const DEFAULT: u32 = URL | MIXED_TYPES | DISCOVER;
    pub const MINIMUM_VIABLE: u32 = PIPELINING | MIXED_TYPES;
}

/// The body of `POST /Discover`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DiscoverRequest {
    #[serde(rename = "DeviceSupportFlags", default)]
    pub device_support_flags: Option<i64>,
    #[serde(rename = "SenderRecordData", default)]
    pub sender_record_data: Option<Vec<u8>>,
}

/// What `/Discover` and `/Ask` answer with.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReceiverInfo {
    #[serde(rename = "ReceiverComputerName")]
    pub computer_name: String,
    #[serde(rename = "ReceiverModelName")]
    pub model_name: String,
    #[serde(rename = "ReceiverMediaCapabilities")]
    pub media_capabilities: Vec<u8>,
    /// Present only when the receiver holds an Apple-issued identity.
    #[serde(
        rename = "ReceiverRecordData",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub record_data: Option<Vec<u8>>,
}

impl ReceiverInfo {
    pub fn new(computer_name: impl Into<String>, model_name: impl Into<String>) -> Self {
        Self {
            computer_name: computer_name.into(),
            model_name: model_name.into(),
            media_capabilities: MEDIA_CAPABILITIES.to_vec(),
            record_data: None,
        }
    }
}

/// `TransferID` is a dictionary, not a bare string.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TransferId {
    pub id: String,
}

/// The kind of transfer. Exactly one key is set.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TransferType {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<plist::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<plist::Value>,
}

impl TransferType {
    pub fn files() -> Self {
        Self {
            files: Some(plist::Value::Dictionary(plist::Dictionary::new())),
            links: None,
        }
    }

    pub fn links() -> Self {
        Self {
            files: None,
            links: Some(plist::Value::Dictionary(plist::Dictionary::new())),
        }
    }

    pub fn is_links(&self) -> bool {
        self.links.is_some()
    }
}

/// One entry of `Files` in an `/Ask` request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AskFile {
    #[serde(rename = "FileName")]
    pub file_name: String,
    #[serde(rename = "FileType")]
    pub file_type: String,
    #[serde(rename = "FileSize")]
    pub file_size: u64,
    #[serde(
        rename = "FileBomPath",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub file_bom_path: Option<String>,
    #[serde(
        rename = "FileIsDirectory",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub file_is_directory: Option<bool>,
    #[serde(
        rename = "ConvertMediaFormats",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub convert_media_formats: Option<bool>,
}

impl AskFile {
    pub fn from_name(name: &str, size: u64) -> Self {
        Self {
            file_name: name.to_string(),
            file_type: uti_for(name).to_string(),
            file_size: size,
            file_bom_path: Some(format!("./{name}")),
            file_is_directory: Some(false),
            convert_media_formats: Some(false),
        }
    }
}

/// The body of `POST /Ask`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AskRequest {
    #[serde(rename = "TransferID", default)]
    pub transfer_id: Option<TransferId>,
    #[serde(rename = "TransferType", default)]
    pub transfer_type: Option<TransferType>,
    #[serde(rename = "SenderID", default)]
    pub sender_id: Option<String>,
    #[serde(rename = "BundleID", default)]
    pub bundle_id: Option<String>,
    #[serde(rename = "SenderComputerName", default)]
    pub sender_computer_name: Option<String>,
    #[serde(rename = "SenderModelName", default)]
    pub sender_model_name: Option<String>,
    #[serde(rename = "SenderRecordData", default)]
    pub sender_record_data: Option<Vec<u8>>,
    #[serde(rename = "Items", default)]
    pub items: Vec<String>,
    #[serde(rename = "Files", default)]
    pub files: Vec<AskFile>,
    #[serde(rename = "ConvertMediaFormats", default)]
    pub convert_media_formats: Option<bool>,
}

impl AskRequest {
    pub fn transfer_id(&self) -> Option<&str> {
        self.transfer_id.as_ref().map(|id| id.id.as_str())
    }
}

/// The Apple uniform type identifier for a file name, used by `/Ask`.
pub fn uti_for(name: &str) -> &'static str {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "jpg" | "jpeg" => "public.jpeg",
        "png" => "public.png",
        "heic" | "heif" => "public.heic",
        "gif" => "com.compuserve.gif",
        "mov" => "com.apple.quicktime-movie",
        "mp4" | "m4v" => "public.mpeg-4",
        "mp3" => "public.mp3",
        "m4a" => "public.mpeg-4-audio",
        "pdf" => "com.adobe.pdf",
        "txt" => "public.plain-text",
        "md" => "net.daringfireball.markdown",
        "csv" => "public.comma-separated-values-text",
        "zip" => "public.zip-archive",
        "pages" => "com.apple.iwork.pages.pages",
        "numbers" => "com.apple.iwork.numbers.numbers",
        "key" => "com.apple.iwork.keynote.key",
        _ => "public.data",
    }
}

/// Encodes a value as a binary property list, the format AirDrop uses.
pub fn to_binary<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    plist::to_writer_binary(&mut out, value)
        .map_err(|error| AirdropError::Plist(error.to_string()))?;
    Ok(out)
}

/// Decodes a binary or XML property list. AirDrop senders always use binary,
/// but accepting XML makes hand-written test fixtures possible.
pub fn from_binary<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    plist::from_bytes(bytes).map_err(|error| AirdropError::Plist(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discover_request_round_trips() {
        let request = DiscoverRequest {
            device_support_flags: Some(DEVICE_SUPPORT_FLAGS),
            sender_record_data: Some(vec![1, 2, 3]),
        };
        let encoded = to_binary(&request).unwrap();
        assert_eq!(&encoded[..6], b"bplist");
        let decoded: DiscoverRequest = from_binary(&encoded).unwrap();
        assert_eq!(decoded.device_support_flags, Some(DEVICE_SUPPORT_FLAGS));
        assert_eq!(decoded.sender_record_data, Some(vec![1, 2, 3]));
    }

    #[test]
    fn missing_discover_fields_are_tolerated() {
        let encoded = to_binary(&plist::Dictionary::new()).unwrap();
        let decoded: DiscoverRequest = from_binary(&encoded).unwrap();
        assert!(decoded.device_support_flags.is_none());
    }

    #[test]
    fn receiver_info_round_trips() {
        let info = ReceiverInfo::new("Linux box", "Linux");
        let decoded: ReceiverInfo = from_binary(&to_binary(&info).unwrap()).unwrap();
        assert_eq!(decoded.computer_name, "Linux box");
        assert_eq!(decoded.media_capabilities, MEDIA_CAPABILITIES);
    }

    #[test]
    fn an_apple_shaped_ask_decodes() {
        let mut file = plist::Dictionary::new();
        file.insert("FileName".into(), plist::Value::String("photo.jpg".into()));
        file.insert(
            "FileType".into(),
            plist::Value::String("public.jpeg".into()),
        );
        file.insert("FileSize".into(), plist::Value::Integer(2048.into()));
        file.insert("FileIsDirectory".into(), plist::Value::Boolean(false));

        let mut transfer_id = plist::Dictionary::new();
        transfer_id.insert("id".into(), plist::Value::String("ABC-123".into()));

        let mut transfer_type = plist::Dictionary::new();
        transfer_type.insert(
            "files".into(),
            plist::Value::Dictionary(plist::Dictionary::new()),
        );

        let mut ask = plist::Dictionary::new();
        ask.insert("TransferID".into(), plist::Value::Dictionary(transfer_id));
        ask.insert(
            "TransferType".into(),
            plist::Value::Dictionary(transfer_type),
        );
        ask.insert(
            "SenderComputerName".into(),
            plist::Value::String("MacBook".into()),
        );
        ask.insert("Items".into(), plist::Value::Array(Vec::new()));
        ask.insert(
            "Files".into(),
            plist::Value::Array(vec![plist::Value::Dictionary(file)]),
        );

        let body = to_binary(&ask).unwrap();
        let decoded: AskRequest = from_binary(&body).unwrap();
        assert_eq!(decoded.transfer_id(), Some("ABC-123"));
        assert!(!decoded.transfer_type.unwrap().is_links());
        assert_eq!(decoded.files[0].file_name, "photo.jpg");
        assert_eq!(decoded.files[0].file_size, 2048);
    }

    #[test]
    fn a_links_transfer_is_recognised() {
        let ask = AskRequest {
            transfer_type: Some(TransferType::links()),
            items: vec!["https://example.com".into()],
            ..AskRequest::default()
        };
        let decoded: AskRequest = from_binary(&to_binary(&ask).unwrap()).unwrap();
        assert!(decoded.transfer_type.unwrap().is_links());
        assert_eq!(decoded.items, vec!["https://example.com"]);
    }

    #[test]
    fn file_entries_use_apple_utis() {
        assert_eq!(AskFile::from_name("a.JPG", 1).file_type, "public.jpeg");
        assert_eq!(AskFile::from_name("a.tar.gz", 1).file_type, "public.data");
        assert_eq!(AskFile::from_name("noext", 1).file_type, "public.data");
        assert_eq!(
            AskFile::from_name("doc.pdf", 1).file_bom_path.as_deref(),
            Some("./doc.pdf")
        );
    }

    #[test]
    fn default_flags_are_viable() {
        assert_eq!(flags::DEFAULT, 0x89);
        assert_ne!(flags::DEFAULT & flags::MINIMUM_VIABLE, 0);
    }
}
