//! Channel control through nl80211, without shelling out to `iw`.
//!
//! AWDL retunes the radio every extended availability window, so the stack has
//! to change channels itself; spawning `iw` in that loop is not an option.
//! This is the minimal generic-netlink client for the two commands involved:
//! `SET_WIPHY` to retune and `GET_INTERFACE` to read the frequency back.
//!
//! Needs `CAP_NET_ADMIN`. The socket is blocking with a one second receive
//! timeout so a dropped reply fails instead of hanging the caller.

use std::io;
use std::mem::size_of;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

use crate::airdrop::awdl::channels;
use crate::airdrop::error::{AirdropError, Result};

const NLMSG_ERROR: u16 = 2;
const NLMSG_DONE: u16 = 3;
const NLM_F_REQUEST: u16 = 0x0001;
const NLM_F_ACK: u16 = 0x0004;

/// `GENL_ID_CTRL`, the fixed family id of the generic-netlink controller.
const GENL_ID_CTRL: u16 = 0x0010;
const CTRL_CMD_GETFAMILY: u8 = 3;
const CTRL_ATTR_FAMILY_ID: u16 = 1;
const CTRL_ATTR_FAMILY_NAME: u16 = 2;

const NL80211_CMD_SET_WIPHY: u8 = 2;
const NL80211_CMD_GET_INTERFACE: u8 = 5;
const NL80211_ATTR_IFINDEX: u16 = 3;
const NL80211_ATTR_WIPHY_FREQ: u16 = 38;

const NLMSG_HEADER_LEN: usize = 16;
const GENL_HEADER_LEN: usize = 4;
const NLA_HEADER_LEN: usize = 4;

/// A generic-netlink socket bound to the `nl80211` family.
pub struct Nl80211 {
    fd: OwnedFd,
    family: u16,
    sequence: u32,
}

impl Nl80211 {
    /// Opens the socket and resolves the `nl80211` family id.
    pub fn connect() -> Result<Self> {
        // SAFETY: socket(2) returns a fresh descriptor or -1.
        let fd = unsafe {
            libc::socket(
                libc::AF_NETLINK,
                libc::SOCK_RAW | libc::SOCK_CLOEXEC,
                libc::NETLINK_GENERIC,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error().into());
        }
        // SAFETY: the descriptor is fresh and not owned anywhere else.
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        bind(fd.as_raw_fd())?;
        set_receive_timeout(fd.as_raw_fd())?;

        let mut socket = Self {
            fd,
            family: 0,
            sequence: 0,
        };
        socket.family = socket.resolve_family("nl80211")?;
        Ok(socket)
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
        self.request(self.family, NLM_F_REQUEST | NLM_F_ACK, &payload)?;
        Ok(())
    }

    /// The frequency an interface is currently tuned to, if it is on a channel.
    pub fn interface_frequency(&mut self, ifindex: u32) -> Result<Option<u32>> {
        let mut attributes = Vec::with_capacity(8);
        push_u32_attribute(&mut attributes, NL80211_ATTR_IFINDEX, ifindex);
        let payload = genl_payload(NL80211_CMD_GET_INTERFACE, &attributes);
        let Some(reply) = self.request(self.family, NLM_F_REQUEST, &payload)? else {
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

    fn resolve_family(&mut self, name: &str) -> Result<u16> {
        let mut attributes = Vec::with_capacity(16);
        push_string_attribute(&mut attributes, CTRL_ATTR_FAMILY_NAME, name);
        let payload = genl_payload(CTRL_CMD_GETFAMILY, &attributes);
        let reply = self.request(GENL_ID_CTRL, NLM_F_REQUEST, &payload)?.ok_or(
            AirdropError::Malformed {
                what: "nl80211 family reply",
                reason: "no reply",
            },
        )?;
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

    /// Sends a request and waits for its reply or acknowledgement. Returns the
    /// payload of the first data reply; `None` means the request was only
    /// acknowledged.
    fn request(&mut self, kind: u16, flags: u16, payload: &[u8]) -> Result<Option<Vec<u8>>> {
        self.sequence = self.sequence.wrapping_add(1);
        let sequence = self.sequence;
        let mut message = Vec::with_capacity(NLMSG_HEADER_LEN + payload.len());
        push_message(&mut message, kind, flags, sequence, payload);
        self.send(&message)?;
        self.receive(sequence)
    }

    fn send(&self, message: &[u8]) -> Result<()> {
        let mut address: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
        address.nl_family = libc::AF_NETLINK as libc::sa_family_t;
        // SAFETY: the message and address are valid for the duration of the
        // call and the descriptor is open.
        let written = unsafe {
            libc::sendto(
                self.fd.as_raw_fd(),
                message.as_ptr().cast(),
                message.len(),
                0,
                &address as *const libc::sockaddr_nl as *const libc::sockaddr,
                size_of::<libc::sockaddr_nl>() as libc::socklen_t,
            )
        };
        if written < 0 {
            return Err(io::Error::last_os_error().into());
        }
        if written as usize != message.len() {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "netlink accepted a partial message",
            )
            .into());
        }
        Ok(())
    }

    fn receive(&mut self, sequence: u32) -> Result<Option<Vec<u8>>> {
        let mut buffer = vec![0u8; 8192];
        loop {
            // SAFETY: the buffer is writable and its length is passed.
            let length = unsafe {
                libc::recv(
                    self.fd.as_raw_fd(),
                    buffer.as_mut_ptr().cast(),
                    buffer.len(),
                    0,
                )
            };
            if length < 0 {
                return Err(io::Error::last_os_error().into());
            }

            // One datagram can carry several netlink messages.
            let datagram = &buffer[..length as usize];
            let mut offset = 0;
            while offset + NLMSG_HEADER_LEN <= datagram.len() {
                let message = &datagram[offset..];
                let message_length = u32::from_le_bytes(message[0..4].try_into().unwrap()) as usize;
                if message_length < NLMSG_HEADER_LEN || message_length > message.len() {
                    break;
                }
                let message = &message[..message_length];
                offset += align4(message_length);

                let kind = u16::from_le_bytes([message[4], message[5]]);
                let seq = u32::from_le_bytes([message[8], message[9], message[10], message[11]]);
                if seq != sequence {
                    continue;
                }
                match kind {
                    NLMSG_ERROR => {
                        if message.len() < NLMSG_HEADER_LEN + 4 {
                            return Err(AirdropError::Malformed {
                                what: "netlink acknowledgement",
                                reason: "no error code",
                            });
                        }
                        let code = i32::from_le_bytes(
                            message[NLMSG_HEADER_LEN..NLMSG_HEADER_LEN + 4]
                                .try_into()
                                .unwrap(),
                        );
                        if code == 0 {
                            return Ok(None);
                        }
                        return Err(io::Error::from_raw_os_error(-code).into());
                    }
                    NLMSG_DONE => return Ok(None),
                    _ => return Ok(Some(message[NLMSG_HEADER_LEN..].to_vec())),
                }
            }
        }
    }
}

fn bind(fd: libc::c_int) -> Result<()> {
    let mut address: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    address.nl_family = libc::AF_NETLINK as libc::sa_family_t;
    // SAFETY: the address is a correctly sized sockaddr_nl and the descriptor
    // is open.
    let bound = unsafe {
        libc::bind(
            fd,
            &address as *const libc::sockaddr_nl as *const libc::sockaddr,
            size_of::<libc::sockaddr_nl>() as libc::socklen_t,
        )
    };
    if bound < 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

fn set_receive_timeout(fd: libc::c_int) -> Result<()> {
    let timeout = libc::timeval {
        tv_sec: 1,
        tv_usec: 0,
    };
    // SAFETY: the timeout is a valid timeval and the descriptor is open.
    let status = unsafe {
        libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_RCVTIMEO,
            &timeout as *const libc::timeval as *const libc::c_void,
            size_of::<libc::timeval>() as libc::socklen_t,
        )
    };
    if status < 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

fn align4(value: usize) -> usize {
    (value + 3) & !3
}

fn genl_payload(command: u8, attributes: &[u8]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(GENL_HEADER_LEN + attributes.len());
    payload.extend_from_slice(&[command, 0, 0, 0]);
    payload.extend_from_slice(attributes);
    payload
}

fn push_message(buffer: &mut Vec<u8>, kind: u16, flags: u16, sequence: u32, payload: &[u8]) {
    let length = NLMSG_HEADER_LEN + payload.len();
    buffer.extend_from_slice(&(length as u32).to_le_bytes());
    buffer.extend_from_slice(&kind.to_le_bytes());
    buffer.extend_from_slice(&flags.to_le_bytes());
    buffer.extend_from_slice(&sequence.to_le_bytes());
    buffer.extend_from_slice(&0u32.to_le_bytes());
    buffer.extend_from_slice(payload);
}

fn push_attribute(buffer: &mut Vec<u8>, kind: u16, payload: &[u8]) {
    let length = NLA_HEADER_LEN + payload.len();
    buffer.extend_from_slice(&(length as u16).to_le_bytes());
    buffer.extend_from_slice(&kind.to_le_bytes());
    buffer.extend_from_slice(payload);
    while !buffer.len().is_multiple_of(4) {
        buffer.push(0);
    }
}

fn push_u32_attribute(buffer: &mut Vec<u8>, kind: u16, value: u32) {
    push_attribute(buffer, kind, &value.to_le_bytes());
}

fn push_string_attribute(buffer: &mut Vec<u8>, kind: u16, value: &str) {
    let mut payload = Vec::with_capacity(value.len() + 1);
    payload.extend_from_slice(value.as_bytes());
    payload.push(0);
    push_attribute(buffer, kind, &payload);
}

/// Finds an attribute by type, skipping the padding after each one.
fn find_attribute(mut bytes: &[u8], wanted: u16) -> Option<&[u8]> {
    while bytes.len() >= NLA_HEADER_LEN {
        let length = u16::from_le_bytes([bytes[0], bytes[1]]) as usize;
        let kind = u16::from_le_bytes([bytes[2], bytes[3]]) & 0x3fff;
        if length < NLA_HEADER_LEN || length > bytes.len() {
            return None;
        }
        if kind == wanted {
            return Some(&bytes[NLA_HEADER_LEN..length]);
        }
        let padded = align4(length);
        if padded > bytes.len() {
            return None;
        }
        bytes = &bytes[padded..];
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_are_padded_to_four_bytes() {
        let mut buffer = Vec::new();
        push_u32_attribute(&mut buffer, NL80211_ATTR_IFINDEX, 3);
        push_string_attribute(&mut buffer, CTRL_ATTR_FAMILY_NAME, "nl80211");
        assert_eq!(
            buffer,
            [
                8, 0, 3, 0, 3, 0, 0, 0, // IFINDEX = 3
                12, 0, 2, 0, b'n', b'l', b'8', b'0', b'2', b'1', b'1', 0,
            ]
        );
        assert_eq!(
            find_attribute(&buffer, NL80211_ATTR_IFINDEX),
            Some([3, 0, 0, 0].as_slice())
        );
        assert_eq!(
            find_attribute(&buffer, CTRL_ATTR_FAMILY_NAME),
            Some(b"nl80211\0".as_slice())
        );
        assert_eq!(find_attribute(&buffer, 4), None);
    }

    #[test]
    fn truncated_attributes_are_ignored() {
        assert_eq!(find_attribute(&[8, 0, 3, 0, 1], 3), None);
        assert_eq!(find_attribute(&[2, 0, 3, 0], 3), None);
    }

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
