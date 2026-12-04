//! Device information exchanged over mDNS and in the connection request.
//!
//! The advertisement is not protobuf: a one-byte header (device type shifted
//! into bits 1-3), 16 random bytes, then the device name prefixed with its
//! length, followed by optional TLV records. The format is what the Android
//! implementation and NearDrop exchange; the TLV records carry the QR-code
//! handshake, which this implementation does not offer.

use crate::quickshare::error::{QuickShareError, Result};
use crate::quickshare::proto::consts;
use std::net::IpAddr;
use std::time::SystemTime;

/// The mDNS service type of Quick Share.
pub const SERVICE_TYPE: &str = "_FC9F5ED42C8A._tcp.local.";

/// The four ASCII characters that identify a device in its advertisement.
pub type EndpointId = [u8; 4];

/// A device found over mDNS.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QuickShareDevice {
    /// The endpoint ID from the mDNS instance name.
    pub endpoint_id: String,

    /// The name the device advertises.
    pub name: String,

    /// The advertised device type, see `consts::DEVICE_*`.
    pub device_type: i32,

    /// The addresses the device's TCP server was resolved to.
    pub addresses: Vec<IpAddr>,

    /// The port of the device's TCP server.
    pub port: u16,

    /// When the device was last resolved.
    pub last_seen: SystemTime,
}

impl QuickShareDevice {
    /// The address to dial: the first IPv4 address, else the first one.
    pub fn dial_address(&self) -> Option<IpAddr> {
        self.addresses
            .iter()
            .find(|address| address.is_ipv4())
            .or_else(|| self.addresses.first())
            .copied()
    }
}

/// The advertised endpoint information.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EndpointInfo {
    pub name: String,
    pub device_type: i32,
}

impl EndpointInfo {
    pub fn serialize(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(18 + self.name.len());
        // Version 0 (3 bits), visibility 0 (1 bit), device type (3 bits),
        // reserved 0 (1 bit). Bit 4 clear means a name follows.
        out.push(((self.device_type.clamp(0, 7) as u8) & 0x07) << 1);
        out.extend_from_slice(&rand::random::<[u8; 16]>());

        let name = self.name.as_bytes();
        let name = &name[..name.len().min(255)];
        out.push(name.len() as u8);
        out.extend_from_slice(name);
        out
    }

    pub fn deserialize(data: &[u8]) -> Option<Self> {
        if data.len() < 17 {
            return None;
        }
        let device_type = ((data[0] & 0x07) >> 1) as i32;
        let has_name = data[0] & 0x10 == 0;
        let name = if has_name {
            let length = *data.get(17)? as usize;
            let name = data.get(18..18 + length)?;
            String::from_utf8(name.to_vec()).ok()?
        } else {
            String::new()
        };
        Some(Self { name, device_type })
    }
}

/// The mDNS instance name for an endpoint: the base64url encoding of the
/// service header and the endpoint ID.
pub fn mdns_instance_name(endpoint_id: &EndpointId) -> String {
    let mut name = Vec::with_capacity(10);
    name.push(0x23);
    name.extend_from_slice(endpoint_id);
    name.extend_from_slice(&[0xFC, 0x9F, 0x5E, 0x00, 0x00]);
    crate::util::base64::encode(name)
}

/// Extracts the endpoint ID from an mDNS instance name, rejecting names that
/// belong to another service.
pub fn endpoint_id_from_instance(instance: &str) -> Option<String> {
    let decoded = crate::util::base64::decode(instance).ok()?;
    if decoded.len() < 10 || decoded[0] != 0x23 {
        return None;
    }
    if decoded.get(5..8) != Some(&[0xFC, 0x9F, 0x5E]) {
        return None;
    }
    String::from_utf8(decoded[1..5].to_vec()).ok()
}

/// A random endpoint ID as the Android implementation generates it: four
/// alphanumeric ASCII characters.
pub fn random_endpoint_id() -> EndpointId {
    const ALPHABET: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let mut id = [0u8; 4];
    let random: [u8; 4] = rand::random();
    for (slot, byte) in id.iter_mut().zip(random) {
        *slot = ALPHABET[byte as usize % ALPHABET.len()];
    }
    id
}

/// Maps a device type to the OS both sides announce in the connection
/// response.
pub fn os_type_for_device(device_type: i32) -> i32 {
    match device_type {
        consts::DEVICE_PHONE | consts::DEVICE_TABLET => consts::OS_ANDROID,
        _ => {
            if cfg!(target_os = "windows") {
                consts::OS_WINDOWS
            } else if cfg!(target_os = "macos") || cfg!(target_os = "ios") {
                consts::OS_APPLE
            } else {
                consts::OS_LINUX
            }
        }
    }
}

/// Rejects endpoint info that cannot be a Quick Share advertisement.
pub fn parse_endpoint_info(encoded: &str) -> Result<EndpointInfo> {
    let decoded = crate::util::base64::decode(encoded)
        .map_err(|_| QuickShareError::Protocol("invalid base64 in the mDNS TXT record".into()))?;
    EndpointInfo::deserialize(&decoded)
        .ok_or_else(|| QuickShareError::Protocol("invalid endpoint info in mDNS".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_info_round_trips() {
        let info = EndpointInfo {
            name: "Grishka's MacBook".to_string(),
            device_type: consts::DEVICE_LAPTOP,
        };
        let parsed = EndpointInfo::deserialize(&info.serialize()).unwrap();
        assert_eq!(parsed, info);
    }

    #[test]
    fn endpoint_info_truncates_a_long_name() {
        let info = EndpointInfo {
            name: "x".repeat(300),
            device_type: consts::DEVICE_PHONE,
        };
        let parsed = EndpointInfo::deserialize(&info.serialize()).unwrap();
        assert_eq!(parsed.name.len(), 255);
        assert_eq!(parsed.device_type, consts::DEVICE_PHONE);
    }

    #[test]
    fn instance_name_round_trips() {
        let id = *b"aB3x";
        let name = mdns_instance_name(&id);
        assert_eq!(name.len(), 14);
        assert_eq!(endpoint_id_from_instance(&name).as_deref(), Some("aB3x"));
    }

    #[test]
    fn foreign_instance_names_are_rejected() {
        assert!(endpoint_id_from_instance("not-base64").is_none());
        assert!(endpoint_id_from_instance(&crate::util::base64::encode([0u8; 10])).is_none());
    }
}
