//! 48-bit MAC addresses as they appear in AWDL frames.

use crate::airdrop::error::{AirdropError, Result};
use std::fmt;
use std::str::FromStr;

pub const BROADCAST: MacAddr = MacAddr([0xff; 6]);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MacAddr(pub [u8; 6]);

impl MacAddr {
    pub const fn new(bytes: [u8; 6]) -> Self {
        Self(bytes)
    }

    /// Generates a locally administered unicast address.
    ///
    /// AWDL nodes do not use the burned-in address of the Wi-Fi card; every
    /// node picks a random address and keeps it for the lifetime of the stack.
    pub fn random_local() -> Self {
        let mut bytes = rand::random::<[u8; 6]>();
        bytes[0] = (bytes[0] | 0x02) & 0xfe;
        Self(bytes)
    }

    pub fn is_multicast(self) -> bool {
        self.0[0] & 0x01 != 0
    }

    pub fn is_locally_administered(self) -> bool {
        self.0[0] & 0x02 != 0
    }

    pub fn octets(self) -> [u8; 6] {
        self.0
    }
}

impl fmt::Display for MacAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d, e, g] = self.0;
        write!(f, "{a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{g:02x}")
    }
}

impl FromStr for MacAddr {
    type Err = AirdropError;

    fn from_str(value: &str) -> Result<Self> {
        let mut bytes = [0u8; 6];
        let mut parts = value.split([':', '-']);
        for byte in bytes.iter_mut() {
            let part = parts.next().ok_or(AirdropError::Malformed {
                what: "MAC address",
                reason: "expected six octets",
            })?;
            if part.len() != 2 {
                return Err(AirdropError::Malformed {
                    what: "MAC address",
                    reason: "octets must be two hex digits",
                });
            }
            *byte = u8::from_str_radix(part, 16).map_err(|_| AirdropError::Malformed {
                what: "MAC address",
                reason: "invalid hex digit",
            })?;
        }
        if parts.next().is_some() {
            return Err(AirdropError::Malformed {
                what: "MAC address",
                reason: "expected six octets",
            });
        }
        Ok(Self(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_and_parses() {
        let addr = MacAddr([0x00, 0x25, 0x00, 0xff, 0x94, 0x73]);
        assert_eq!(addr.to_string(), "00:25:00:ff:94:73");
        assert_eq!("00:25:00:ff:94:73".parse::<MacAddr>().unwrap(), addr);
        assert_eq!("00-25-00-FF-94-73".parse::<MacAddr>().unwrap(), addr);
        assert!("00:25:00:ff:94".parse::<MacAddr>().is_err());
        assert!("00:25:00:ff:94:73:00".parse::<MacAddr>().is_err());
        assert!("zz:25:00:ff:94:73".parse::<MacAddr>().is_err());
    }

    #[test]
    fn random_addresses_are_local_unicast() {
        for _ in 0..64 {
            let addr = MacAddr::random_local();
            assert!(!addr.is_multicast());
            assert!(addr.is_locally_administered());
        }
    }
}
