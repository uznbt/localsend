//! Raw 802.11 transport on top of a Linux monitor interface.
//!
//! AWDL needs frames that never pass through the kernel's TCP/IP stack: every
//! action frame is injected as-is and every frame the card receives is read
//! back with its radiotap header. `AF_PACKET` gives exactly that. Creating the
//! monitor interface and tuning its channel stay outside this module, because
//! both are privileged operations the caller has to opt into.

use std::ffi::CString;
use std::io;
use std::mem::size_of;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

/// A monitor interface opened for raw frame transmission and reception.
pub struct MonitorSocket {
    fd: OwnedFd,
    ifindex: u32,
    interface: String,
}

impl MonitorSocket {
    /// Opens `interface`, which must already be in monitor mode.
    ///
    /// Requires `CAP_NET_RAW` (root, or a capability on the binary).
    pub fn open(interface: &str) -> io::Result<Self> {
        let name = CString::new(interface).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "interface name contains a NUL byte",
            )
        })?;
        // SAFETY: `name` is a valid NUL-terminated string for the duration of
        // the call; the function only reads it.
        let ifindex = unsafe { libc::if_nametoindex(name.as_ptr()) };
        if ifindex == 0 {
            return Err(io::Error::last_os_error());
        }

        // AF_PACKET wants the protocol in network byte order.
        let protocol = (libc::ETH_P_ALL as u16).to_be();
        // SAFETY: a plain socket(2) call with constant arguments.
        let raw = unsafe {
            libc::socket(
                libc::AF_PACKET,
                libc::SOCK_RAW | libc::SOCK_CLOEXEC,
                protocol as i32,
            )
        };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `raw` is a fresh descriptor owned by this function.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };

        let address = sockaddr_ll(ifindex, protocol);
        // SAFETY: `address` is a correctly sized sockaddr_ll and `fd` is open.
        let result = unsafe {
            libc::bind(
                fd.as_raw_fd(),
                &address as *const libc::sockaddr_ll as *const libc::sockaddr,
                size_of::<libc::sockaddr_ll>() as libc::socklen_t,
            )
        };
        if result < 0 {
            return Err(io::Error::last_os_error());
        }

        let socket = Self {
            fd,
            ifindex,
            interface: interface.to_owned(),
        };
        socket.set_receive_buffer(4 * 1024 * 1024)?;
        Ok(socket)
    }

    pub fn interface(&self) -> &str {
        &self.interface
    }

    pub fn ifindex(&self) -> u32 {
        self.ifindex
    }

    /// The interface's hardware address, which AWDL uses as the node address.
    pub fn hardware_address(&self) -> io::Result<crate::airdrop::awdl::mac::MacAddr> {
        // SAFETY: socket(2) returns a fresh descriptor or -1.
        let raw = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0) };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the descriptor is fresh and owned by this function.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };

        let mut request: libc::ifreq = unsafe { std::mem::zeroed() };
        for (slot, byte) in request.ifr_name.iter_mut().zip(self.interface.bytes()) {
            *slot = byte as libc::c_char;
        }
        // SAFETY: the descriptor is open and the request is a valid ifreq.
        if unsafe { libc::ioctl(fd.as_raw_fd(), libc::SIOCGIFHWADDR, &mut request) } < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: SIOCGIFHWADDR filled in the hardware address.
        let address = unsafe { request.ifr_ifru.ifru_hwaddr.sa_data };
        let mut bytes = [0u8; 6];
        for (slot, byte) in bytes.iter_mut().zip(address) {
            *slot = byte as u8;
        }
        Ok(crate::airdrop::awdl::mac::MacAddr(bytes))
    }

    /// Sends one frame. The buffer must include the radiotap header.
    pub fn send(&self, frame: &[u8]) -> io::Result<()> {
        // SAFETY: the frame pointer and length describe a live slice, and the
        // socket is bound to the monitor interface.
        let written = unsafe {
            libc::send(
                self.fd.as_raw_fd(),
                frame.as_ptr() as *const libc::c_void,
                frame.len(),
                0,
            )
        };
        if written < 0 {
            return Err(io::Error::last_os_error());
        }
        if written as usize != frame.len() {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "monitor socket accepted a partial frame",
            ));
        }
        Ok(())
    }

    /// Receives one frame into `buffer` and returns its length.
    pub fn recv(&self, buffer: &mut [u8]) -> io::Result<usize> {
        // SAFETY: the buffer pointer and length describe a live slice.
        let read = unsafe {
            libc::recv(
                self.fd.as_raw_fd(),
                buffer.as_mut_ptr() as *mut libc::c_void,
                buffer.len(),
                0,
            )
        };
        if read < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(read as usize)
    }

    pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        // SAFETY: fcntl only inspects and updates flags on an open descriptor.
        let flags = unsafe { libc::fcntl(self.fd.as_raw_fd(), libc::F_GETFL) };
        if flags < 0 {
            return Err(io::Error::last_os_error());
        }
        let flags = if nonblocking {
            flags | libc::O_NONBLOCK
        } else {
            flags & !libc::O_NONBLOCK
        };
        // SAFETY: same as above, with the descriptor still open.
        if unsafe { libc::fcntl(self.fd.as_raw_fd(), libc::F_SETFL, flags) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn set_receive_buffer(&self, bytes: usize) -> io::Result<()> {
        let bytes = bytes as libc::c_int;
        // SAFETY: the option value points to a live c_int of the right size.
        let result = unsafe {
            libc::setsockopt(
                self.fd.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_RCVBUF,
                &bytes as *const libc::c_int as *const libc::c_void,
                size_of::<libc::c_int>() as libc::socklen_t,
            )
        };
        if result < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

impl AsRawFd for MonitorSocket {
    fn as_raw_fd(&self) -> std::os::fd::RawFd {
        self.fd.as_raw_fd()
    }
}

fn sockaddr_ll(ifindex: u32, protocol: u16) -> libc::sockaddr_ll {
    libc::sockaddr_ll {
        sll_family: libc::AF_PACKET as u16,
        sll_protocol: protocol,
        sll_ifindex: ifindex as libc::c_int,
        sll_hatype: 0,
        sll_pkttype: 0,
        sll_halen: 0,
        sll_addr: [0; 8],
    }
}
