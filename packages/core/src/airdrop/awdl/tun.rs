//! The `awdl0` TUN device: IPv6 packets in, AWDL frames out.
//!
//! AWDL carries IPv6, not Ethernet, so the stack uses a TUN device
//! (`IFF_TUN | IFF_NO_PI`) instead of a TAP. Creating and configuring the
//! device needs `CAP_NET_ADMIN`; reading and writing it only needs the
//! descriptor.
//!
//! Writing to the descriptor injects a packet into the kernel as if it had
//! arrived on `awdl0`; reading returns the packets the kernel wants to send.

use std::fs::OpenOptions;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;

use crate::airdrop::error::{AirdropError, Result};

/// `_IOW('T', 202, int)`: attach to the TUN device named in the request.
///
/// This is the asm-generic encoding used by x86, arm and riscv. Architectures
/// with different `_IOC` direction bits (mips, powerpc) would need their own
/// value.
const TUNSETIFF: libc::c_ulong = 0x4004_54ca;
const IFF_TUN: libc::c_short = 0x0001;
const IFF_NO_PI: libc::c_short = 0x1000;

/// An open TUN interface carrying IPv6 packets.
pub struct TunDevice {
    fd: OwnedFd,
    name: String,
}

impl TunDevice {
    /// Attaches to `/dev/net/tun` under `name`, creating the interface if the
    /// kernel does not know it yet.
    pub fn create(name: &str) -> Result<Self> {
        if name.is_empty() || name.len() >= libc::IFNAMSIZ {
            return Err(AirdropError::Malformed {
                what: "TUN interface name",
                reason: "must be 1 to 15 bytes",
            });
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open("/dev/net/tun")?;
        let fd = OwnedFd::from(file);

        let mut request = ifreq(name);
        request.ifr_ifru.ifru_flags = IFF_TUN | IFF_NO_PI;
        ioctl(fd.as_raw_fd(), TUNSETIFF, &mut request)?;

        Ok(Self {
            fd,
            name: ifreq_name(&request),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The interface index the kernel assigned to the device.
    pub fn ifindex(&self) -> Result<u32> {
        let name =
            std::ffi::CString::new(self.name.clone()).map_err(|_| AirdropError::Malformed {
                what: "TUN interface name",
                reason: "contains a NUL byte",
            })?;
        // SAFETY: `name` is a valid NUL-terminated string.
        let index = unsafe { libc::if_nametoindex(name.as_ptr()) };
        if index == 0 {
            return Err(io::Error::last_os_error().into());
        }
        Ok(index)
    }

    /// Sets the interface MTU. IPv6 needs at least 1280 bytes.
    pub fn set_mtu(&self, mtu: u32) -> Result<()> {
        let socket = interface_socket()?;
        let mut request = ifreq(&self.name);
        request.ifr_ifru.ifru_mtu =
            libc::c_int::try_from(mtu).map_err(|_| AirdropError::Unsupported {
                what: "MTU",
                value: mtu.to_string(),
            })?;
        ioctl(socket.as_raw_fd(), libc::SIOCSIFMTU, &mut request)
    }

    /// Brings the interface up without touching the flags already set.
    pub fn set_up(&self) -> Result<()> {
        let socket = interface_socket()?;
        let mut request = ifreq(&self.name);
        ioctl(socket.as_raw_fd(), libc::SIOCGIFFLAGS, &mut request)?;
        // SAFETY: SIOCGIFFLAGS filled in the flags field.
        let flags = unsafe { request.ifr_ifru.ifru_flags };
        request.ifr_ifru.ifru_flags = flags | libc::IFF_UP as libc::c_short;
        ioctl(socket.as_raw_fd(), libc::SIOCSIFFLAGS, &mut request)
    }

    /// Hands one packet to the kernel as if it arrived on the interface.
    pub fn send(&self, packet: &[u8]) -> Result<()> {
        // SAFETY: the packet is readable for its length and the descriptor is
        // open.
        let written =
            unsafe { libc::write(self.fd.as_raw_fd(), packet.as_ptr().cast(), packet.len()) };
        if written < 0 {
            return Err(io::Error::last_os_error().into());
        }
        if written as usize != packet.len() {
            return Err(
                io::Error::new(io::ErrorKind::WriteZero, "TUN accepted a partial packet").into(),
            );
        }
        Ok(())
    }

    /// Reads one packet the kernel wants to send, or returns `WouldBlock`.
    pub fn recv(&self, buffer: &mut [u8]) -> Result<usize> {
        // SAFETY: the buffer is writable for its length and the descriptor is
        // open.
        let read = unsafe {
            libc::read(
                self.fd.as_raw_fd(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
            )
        };
        if read < 0 {
            return Err(io::Error::last_os_error().into());
        }
        Ok(read as usize)
    }
}

impl AsRawFd for TunDevice {
    fn as_raw_fd(&self) -> libc::c_int {
        self.fd.as_raw_fd()
    }
}

fn ifreq(name: &str) -> libc::ifreq {
    let mut request: libc::ifreq = unsafe { std::mem::zeroed() };
    for (slot, byte) in request.ifr_name.iter_mut().zip(name.bytes()) {
        *slot = byte as libc::c_char;
    }
    request
}

fn ifreq_name(request: &libc::ifreq) -> String {
    let bytes: Vec<u8> = request
        .ifr_name
        .iter()
        .take_while(|byte| **byte != 0)
        .map(|byte| *byte as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn interface_socket() -> Result<OwnedFd> {
    // SAFETY: socket(2) returns a fresh descriptor or -1.
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: the descriptor is fresh and not owned anywhere else.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn ioctl(fd: libc::c_int, request: libc::c_ulong, value: &mut libc::ifreq) -> Result<()> {
    // SAFETY: the descriptor is open and the request is a valid ifreq.
    let status = unsafe { libc::ioctl(fd, request, value as *mut libc::ifreq) };
    if status < 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interface_names_round_trip_through_ifreq() {
        let request = ifreq("awdl0");
        assert_eq!(ifreq_name(&request), "awdl0");
        assert_eq!(request.ifr_name[5], 0);
    }

    #[test]
    fn long_names_are_rejected_before_the_syscall() {
        let name = "a".repeat(libc::IFNAMSIZ);
        assert!(TunDevice::create(&name).is_err());
    }
}
