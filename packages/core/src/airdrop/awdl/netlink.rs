//! Minimal netlink plumbing shared by the nl80211 and rtnetlink clients.
//!
//! Both only need the same three things: open a socket, send one request and
//! read its reply, and build the `nlmsghdr`/`nlattr` byte strings. Everything
//! here is transport, not policy, so it stays in one place.

use std::io;
use std::mem::size_of;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

use crate::airdrop::error::{AirdropError, Result};

pub const NLMSG_ERROR: u16 = 2;
pub const NLMSG_DONE: u16 = 3;
pub const NLM_F_REQUEST: u16 = 0x0001;
pub const NLM_F_ACK: u16 = 0x0004;
pub const NLM_F_EXCL: u16 = 0x0200;
pub const NLM_F_CREATE: u16 = 0x0400;

pub const NLMSG_HEADER_LEN: usize = 16;
pub const NLA_HEADER_LEN: usize = 4;
/// Marks a nested attribute; parsers ignore it.
pub const NLA_F_NESTED: u16 = 0x8000;

/// A netlink socket that sends one request at a time and waits for its reply.
///
/// The socket is blocking with a one second receive timeout, so a dropped
/// reply fails instead of hanging the caller.
pub struct NetlinkSocket {
    fd: OwnedFd,
    sequence: u32,
}

impl NetlinkSocket {
    pub fn connect(protocol: libc::c_int) -> Result<Self> {
        // SAFETY: socket(2) returns a fresh descriptor or -1.
        let fd = unsafe {
            libc::socket(
                libc::AF_NETLINK,
                libc::SOCK_RAW | libc::SOCK_CLOEXEC,
                protocol,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error().into());
        }
        // SAFETY: the descriptor is fresh and not owned anywhere else.
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        bind(fd.as_raw_fd())?;
        set_receive_timeout(fd.as_raw_fd())?;
        Ok(Self { fd, sequence: 0 })
    }

    /// Sends a request and waits for its reply or acknowledgement. Returns the
    /// payload of the first data reply; `None` means the request was only
    /// acknowledged.
    pub fn request(&mut self, kind: u16, flags: u16, payload: &[u8]) -> Result<Option<Vec<u8>>> {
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

pub fn align4(value: usize) -> usize {
    (value + 3) & !3
}

pub fn push_message(buffer: &mut Vec<u8>, kind: u16, flags: u16, sequence: u32, payload: &[u8]) {
    let length = NLMSG_HEADER_LEN + payload.len();
    buffer.extend_from_slice(&(length as u32).to_le_bytes());
    buffer.extend_from_slice(&kind.to_le_bytes());
    buffer.extend_from_slice(&flags.to_le_bytes());
    buffer.extend_from_slice(&sequence.to_le_bytes());
    buffer.extend_from_slice(&0u32.to_le_bytes());
    buffer.extend_from_slice(payload);
}

pub fn push_attribute(buffer: &mut Vec<u8>, kind: u16, payload: &[u8]) {
    let length = NLA_HEADER_LEN + payload.len();
    buffer.extend_from_slice(&(length as u16).to_le_bytes());
    buffer.extend_from_slice(&kind.to_le_bytes());
    buffer.extend_from_slice(payload);
    while !buffer.len().is_multiple_of(4) {
        buffer.push(0);
    }
}

pub fn push_u32_attribute(buffer: &mut Vec<u8>, kind: u16, value: u32) {
    push_attribute(buffer, kind, &value.to_le_bytes());
}

pub fn push_string_attribute(buffer: &mut Vec<u8>, kind: u16, value: &str) {
    let mut payload = Vec::with_capacity(value.len() + 1);
    payload.extend_from_slice(value.as_bytes());
    payload.push(0);
    push_attribute(buffer, kind, &payload);
}

/// Finds an attribute by type, skipping the padding after each one.
pub fn find_attribute(mut bytes: &[u8], wanted: u16) -> Option<&[u8]> {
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
        push_u32_attribute(&mut buffer, 3, 3);
        push_string_attribute(&mut buffer, 2, "nl80211");
        assert_eq!(
            buffer,
            [
                8, 0, 3, 0, 3, 0, 0, 0, // u32 attribute 3 = 3
                12, 0, 2, 0, b'n', b'l', b'8', b'0', b'2', b'1', b'1', 0,
            ]
        );
        assert_eq!(find_attribute(&buffer, 3), Some([3, 0, 0, 0].as_slice()));
        assert_eq!(find_attribute(&buffer, 2), Some(b"nl80211\0".as_slice()));
        assert_eq!(find_attribute(&buffer, 4), None);
    }

    #[test]
    fn truncated_attributes_are_ignored() {
        assert_eq!(find_attribute(&[8, 0, 3, 0, 1], 3), None);
        assert_eq!(find_attribute(&[2, 0, 3, 0], 3), None);
    }
}
