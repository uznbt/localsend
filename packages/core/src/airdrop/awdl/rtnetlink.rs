//! Adding the AWDL link-local address without shelling out to `ip`.
//!
//! The TUN device comes up without any address, and `SIOCSIFADDR` cannot carry
//! IPv6, so the address has to go through rtnetlink: `RTM_NEWADDR` with an
//! `ifaddrmsg` and `IFA_LOCAL`/`IFA_ADDRESS` attributes. DAD is disabled, as
//! there is no duplicate to detect on a point-to-point link.
//!
//! Needs `CAP_NET_ADMIN`.

use crate::airdrop::awdl::netlink::{
    push_attribute, push_u32_attribute, NetlinkSocket, NLA_F_NESTED, NLM_F_ACK, NLM_F_CREATE,
    NLM_F_EXCL, NLM_F_REQUEST,
};
use crate::airdrop::error::Result;

const RTM_SETLINK: u16 = 19;
const RTM_NEWADDR: u16 = 20;
const IFLA_AF_SPEC: u16 = 26;
const IFLA_INET6_ADDR_GEN_MODE: u16 = 8;
const IN6_ADDR_GEN_MODE_NONE: u8 = 1;
const IFA_ADDRESS: u16 = 1;
const IFA_LOCAL: u16 = 2;
const IFA_FLAGS: u16 = 8;
const IFA_F_NODAD: u32 = 0x0002;
const AF_INET6: u8 = 10;
/// The same number as an `nlattr` type inside `IFLA_AF_SPEC`.
const AF_INET6_ATTR: u16 = 10;

/// A route-netlink socket used to configure interfaces.
pub struct Rtnetlink {
    socket: NetlinkSocket,
}

impl Rtnetlink {
    pub fn connect() -> Result<Self> {
        Ok(Self {
            socket: NetlinkSocket::connect(libc::NETLINK_ROUTE)?,
        })
    }

    /// Stops the kernel from generating its own link-local address.
    ///
    /// A TUN device has no hardware address, so IPv6 autoconfiguration invents
    /// a stable-privacy address next to the EUI-64 one AWDL needs. Peers could
    /// then pick the wrong source, and a privacy address cannot be mapped back
    /// to an AWDL address.
    pub fn disable_ipv6_address_generation(&mut self, ifindex: u32) -> Result<()> {
        let payload = link_payload(ifindex);
        self.socket
            .request(RTM_SETLINK, NLM_F_REQUEST | NLM_F_ACK, &payload)?;
        Ok(())
    }

    /// Assigns an IPv6 address to an interface. An address that is already
    /// present is not an error.
    pub fn add_ipv6_address(
        &mut self,
        ifindex: u32,
        address: [u8; 16],
        prefix_len: u8,
    ) -> Result<()> {
        let payload = address_payload(ifindex, address, prefix_len);
        match self.socket.request(
            RTM_NEWADDR,
            NLM_F_REQUEST | NLM_F_CREATE | NLM_F_EXCL | NLM_F_ACK,
            &payload,
        ) {
            Ok(_) => Ok(()),
            Err(crate::airdrop::error::AirdropError::Io(error))
                if error.raw_os_error() == Some(libc::EEXIST) =>
            {
                Ok(())
            }
            Err(error) => Err(error),
        }
    }
}

fn address_payload(ifindex: u32, address: [u8; 16], prefix_len: u8) -> Vec<u8> {
    // `struct ifaddrmsg`: family, prefix length, flags, scope, interface index.
    let mut payload = Vec::with_capacity(8 + 2 * (4 + 16) + 8);
    payload.push(AF_INET6);
    payload.push(prefix_len);
    payload.push(0);
    payload.push(0);
    payload.extend_from_slice(&ifindex.to_le_bytes());
    push_attribute(&mut payload, IFA_LOCAL, &address);
    push_attribute(&mut payload, IFA_ADDRESS, &address);
    push_u32_attribute(&mut payload, IFA_FLAGS, IFA_F_NODAD);
    payload
}

fn link_payload(ifindex: u32) -> Vec<u8> {
    // `struct ifinfomsg`: family, pad, type, interface index, flags, change.
    let mut payload = Vec::with_capacity(16 + 12 + 8 + 8);
    payload.push(libc::AF_UNSPEC as u8);
    payload.push(0);
    payload.extend_from_slice(&0u16.to_le_bytes());
    payload.extend_from_slice(&(ifindex as i32).to_le_bytes());
    payload.extend_from_slice(&0u32.to_le_bytes());
    payload.extend_from_slice(&0u32.to_le_bytes());

    let mut inet6 = Vec::new();
    push_attribute(
        &mut inet6,
        IFLA_INET6_ADDR_GEN_MODE,
        &[IN6_ADDR_GEN_MODE_NONE],
    );
    let mut spec = Vec::new();
    push_attribute(&mut spec, AF_INET6_ATTR | NLA_F_NESTED, &inet6);
    push_attribute(&mut payload, IFLA_AF_SPEC | NLA_F_NESTED, &spec);
    payload
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::airdrop::awdl::netlink::find_attribute;

    #[test]
    fn the_address_message_carries_both_attributes() {
        let address = [
            0xfe, 0x80, 0, 0, 0, 0, 0, 0, 0x12, 0x34, 0x56, 0xff, 0xfe, 0x78, 0x9a, 0xbc,
        ];
        let payload = address_payload(7, address, 64);

        assert_eq!(payload[0], AF_INET6);
        assert_eq!(payload[1], 64);
        assert_eq!(payload[4..8], 7u32.to_le_bytes());
        assert_eq!(
            find_attribute(&payload[8..], IFA_LOCAL),
            Some(address.as_slice())
        );
        assert_eq!(
            find_attribute(&payload[8..], IFA_ADDRESS),
            Some(address.as_slice())
        );
        assert_eq!(
            find_attribute(&payload[8..], IFA_FLAGS),
            Some(IFA_F_NODAD.to_le_bytes().as_slice())
        );
    }

    #[test]
    fn the_link_message_disables_address_generation() {
        let payload = link_payload(7);
        assert_eq!(payload[0], libc::AF_UNSPEC as u8);
        assert_eq!(payload[4..8], 7i32.to_le_bytes());
        let spec = find_attribute(&payload[16..], IFLA_AF_SPEC).unwrap();
        let inet6 = find_attribute(spec, AF_INET6_ATTR).unwrap();
        assert_eq!(
            find_attribute(inet6, IFLA_INET6_ADDR_GEN_MODE),
            Some([IN6_ADDR_GEN_MODE_NONE].as_slice())
        );
    }
}
