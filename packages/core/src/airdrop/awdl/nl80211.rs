//! Channel control through nl80211, without shelling out to `iw`.
//!
//! AWDL retunes the radio every extended availability window, so the stack has
//! to change channels itself; spawning `iw` in that loop is not an option.
//! This is the minimal generic-netlink client for the two commands involved:
//! `SET_WIPHY` to retune and `GET_INTERFACE` to read the frequency back.
//!
//! Needs `CAP_NET_ADMIN`.

use crate::airdrop::awdl::channels;
use crate::airdrop::awdl::netlink::{
    find_attribute, push_string_attribute, push_u32_attribute, NetlinkSocket, NLM_F_ACK,
    NLM_F_REQUEST,
};
use crate::airdrop::error::{AirdropError, Result};

/// `GENL_ID_CTRL`, the fixed family id of the generic-netlink controller.
const GENL_ID_CTRL: u16 = 0x0010;
const CTRL_CMD_GETFAMILY: u8 = 3;
const CTRL_ATTR_FAMILY_ID: u16 = 1;
const CTRL_ATTR_FAMILY_NAME: u16 = 2;

const NL80211_CMD_SET_WIPHY: u8 = 2;
const NL80211_CMD_GET_INTERFACE: u8 = 5;
const NL80211_ATTR_IFINDEX: u16 = 3;
const NL80211_ATTR_WIPHY_FREQ: u16 = 38;

const GENL_HEADER_LEN: usize = 4;

/// A generic-netlink socket bound to the `nl80211` family.
pub struct Nl80211 {
    socket: NetlinkSocket,
    family: u16,
}

impl Nl80211 {
    /// Opens the socket and resolves the `nl80211` family id.
    pub fn connect() -> Result<Self> {
        let mut socket = NetlinkSocket::connect(libc::NETLINK_GENERIC)?;
        let family = resolve_family(&mut socket, "nl80211")?;
        Ok(Self { socket, family })
    }

    /// The resolved `nl80211` family id, as used in netlink headers.
    pub fn family(&self) -> u16 {
        self.family
    }

    /// Retunes an interface to an 802.11 channel and returns its frequency.
    pub fn set_channel(&mut self, ifindex: u32, channel: u8) -> Result<u32> {
        let frequency = channels::frequency(channel).ok_or_else(|| AirdropError::Unsupported {
            what: "802.11 channel",
            value: channel.to_string(),
        })?;
        self.set_frequency(ifindex, frequency)?;
        Ok(frequency)
    }

    /// Retunes an interface to a centre frequency in MHz.
    pub fn set_frequency(&mut self, ifindex: u32, frequency: u32) -> Result<()> {
        let mut attributes = Vec::with_capacity(16);
        push_u32_attribute(&mut attributes, NL80211_ATTR_IFINDEX, ifindex);
        push_u32_attribute(&mut attributes, NL80211_ATTR_WIPHY_FREQ, frequency);
        let payload = genl_payload(NL80211_CMD_SET_WIPHY, &attributes);
        self.socket
            .request(self.family, NLM_F_REQUEST | NLM_F_ACK, &payload)?;
        Ok(())
    }

    /// The frequency an interface is currently tuned to, if it is on a channel.
    pub fn interface_frequency(&mut self, ifindex: u32) -> Result<Option<u32>> {
        let mut attributes = Vec::with_capacity(8);
        push_u32_attribute(&mut attributes, NL80211_ATTR_IFINDEX, ifindex);
        let payload = genl_payload(NL80211_CMD_GET_INTERFACE, &attributes);
        let Some(reply) = self.socket.request(self.family, NLM_F_REQUEST, &payload)? else {
            return Ok(None);
        };
        if reply.len() < GENL_HEADER_LEN {
            return Err(AirdropError::Malformed {
                what: "nl80211 interface reply",
                reason: "shorter than a generic-netlink header",
            });
        }
        let Some(value) = find_attribute(&reply[GENL_HEADER_LEN..], NL80211_ATTR_WIPHY_FREQ) else {
            return Ok(None);
        };
        let frequency = value.try_into().map_err(|_| AirdropError::Malformed {
            what: "nl80211 frequency",
            reason: "expected four bytes",
        })?;
        Ok(Some(u32::from_le_bytes(frequency)))
    }
}

fn resolve_family(socket: &mut NetlinkSocket, name: &str) -> Result<u16> {
    let mut attributes = Vec::with_capacity(16);
    push_string_attribute(&mut attributes, CTRL_ATTR_FAMILY_NAME, name);
    let payload = genl_payload(CTRL_CMD_GETFAMILY, &attributes);
    let reply = socket
        .request(GENL_ID_CTRL, NLM_F_REQUEST, &payload)?
        .ok_or(AirdropError::Malformed {
            what: "nl80211 family reply",
            reason: "no reply",
        })?;
    if reply.len() < GENL_HEADER_LEN {
        return Err(AirdropError::Malformed {
            what: "nl80211 family reply",
            reason: "shorter than a generic-netlink header",
        });
    }
    let id = find_attribute(&reply[GENL_HEADER_LEN..], CTRL_ATTR_FAMILY_ID)
        .ok_or(AirdropError::Malformed {
            what: "nl80211 family reply",
            reason: "no family id",
        })?
        .try_into()
        .map_err(|_| AirdropError::Malformed {
            what: "nl80211 family id",
            reason: "expected two bytes",
        })?;
    Ok(u16::from_le_bytes(id))
}

fn genl_payload(command: u8, attributes: &[u8]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(GENL_HEADER_LEN + attributes.len());
    payload.extend_from_slice(&[command, 0, 0, 0]);
    payload.extend_from_slice(attributes);
    payload
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::airdrop::awdl::netlink::{push_message, NLM_F_REQUEST};

    #[test]
    fn a_set_channel_message_is_well_formed() {
        let mut attributes = Vec::new();
        push_u32_attribute(&mut attributes, NL80211_ATTR_IFINDEX, 3);
        push_u32_attribute(&mut attributes, NL80211_ATTR_WIPHY_FREQ, 5745);
        let payload = genl_payload(NL80211_CMD_SET_WIPHY, &attributes);
        let mut message = Vec::new();
        push_message(&mut message, 0x002a, NLM_F_REQUEST | NLM_F_ACK, 7, &payload);

        assert_eq!(
            u32::from_le_bytes(message[0..4].try_into().unwrap()) as usize,
            message.len()
        );
        assert_eq!(u16::from_le_bytes([message[4], message[5]]), 0x002a);
        assert_eq!(
            u16::from_le_bytes([message[6], message[7]]),
            NLM_F_REQUEST | NLM_F_ACK
        );
        assert_eq!(u32::from_le_bytes(message[8..12].try_into().unwrap()), 7);
        assert_eq!(message[16], NL80211_CMD_SET_WIPHY);
        assert_eq!(message[17], 0);
        assert_eq!(
            find_attribute(&message[20..], NL80211_ATTR_WIPHY_FREQ),
            Some(5745u32.to_le_bytes().as_slice())
        );
    }

    #[test]
    fn every_social_channel_has_a_frequency() {
        for channel in channels::SOCIAL_CHANNELS {
            assert!(channels::frequency(channel).is_some(), "{channel}");
        }
    }
}
