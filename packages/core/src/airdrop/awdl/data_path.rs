//! IPv6 over AWDL data frames.
//!
//! The kernel sees an ordinary IPv6 interface; this is the translation layer
//! between its packets and the 802.11 data frames the AWDL link layer sends.
//! Peers address each other by the link-local address EUI-64 derives from
//! their AWDL address, so a frame's `addr2` is enough to answer.

use crate::airdrop::awdl::frame::{build_data_frame, DataFrame, ParsedFrame, ETHERTYPE_IPV6};
use crate::airdrop::awdl::mac::{MacAddr, BROADCAST};

/// Wraps IPv6 packets in 802.11 data frames and unwraps them again.
pub struct DataPath {
    local: MacAddr,
    sequence: u16,
}

impl DataPath {
    pub fn new(local: MacAddr) -> Self {
        Self { local, sequence: 0 }
    }

    pub fn local(&self) -> MacAddr {
        self.local
    }

    /// Wraps an IPv6 packet in an 802.11 data frame addressed to `peer`.
    ///
    /// Multicast packets (mDNS, neighbour discovery) go to [`BROADCAST`]; the
    /// runtime decides that, not this layer.
    pub fn encapsulate(&mut self, packet: &[u8], peer: MacAddr) -> Vec<u8> {
        self.sequence = self.sequence.wrapping_add(1);
        let data = DataFrame::new(self.sequence, ETHERTYPE_IPV6, packet.to_vec());
        build_data_frame(self.local, peer, self.sequence, &data)
    }

    /// True when a parsed frame is addressed to this node.
    pub fn accepts(&self, frame: &ParsedFrame) -> bool {
        let header = frame.header();
        header.addr1 == self.local || header.addr1 == BROADCAST
    }

    /// The sender and IPv6 packet carried by an AWDL data frame.
    pub fn decapsulate<'a>(&self, frame: &'a ParsedFrame) -> Option<(MacAddr, &'a [u8])> {
        match frame {
            ParsedFrame::Data { header, data } if data.ethertype == ETHERTYPE_IPV6 => {
                Some((header.addr2, &data.payload))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::airdrop::awdl::frame::parse_frame;

    const ALICE: MacAddr = MacAddr([0x12, 0xd4, 0x74, 0x81, 0x2d, 0xf6]);
    const BOB: MacAddr = MacAddr([0x9a, 0x11, 0x22, 0x33, 0x44, 0x55]);

    fn packet() -> Vec<u8> {
        let mut packet = vec![0x60, 0, 0, 0, 0, 0, 0x3a, 0x40];
        packet.extend_from_slice(&ALICE.link_local().octets());
        packet.extend_from_slice(&BOB.link_local().octets());
        packet.extend_from_slice(&[0x80, 0, 0, 0, 0, 1]);
        packet
    }

    #[test]
    fn ipv6_packets_round_trip_between_peers() {
        let mut alice = DataPath::new(ALICE);
        let bob = DataPath::new(BOB);
        let packet = packet();

        let frame = alice.encapsulate(&packet, BOB);
        let parsed = parse_frame(&frame).unwrap();

        assert!(bob.accepts(&parsed));
        assert!(!alice.accepts(&parsed));
        let (sender, payload) = bob.decapsulate(&parsed).unwrap();
        assert_eq!(sender, ALICE);
        assert_eq!(payload, packet);
    }

    #[test]
    fn every_frame_gets_a_new_sequence() {
        let mut path = DataPath::new(ALICE);
        let sequence = |frame: &[u8]| match parse_frame(frame).unwrap() {
            ParsedFrame::Data { data, .. } => data.seq,
            _ => panic!("not a data frame"),
        };
        let first = path.encapsulate(&packet(), BOB);
        let second = path.encapsulate(&packet(), BOB);
        assert_eq!(sequence(&second), sequence(&first).wrapping_add(1));
    }

    #[test]
    fn decapsulation_does_not_filter_addresses() {
        let mut alice = DataPath::new(ALICE);
        let frame = alice.encapsulate(&packet(), BOB);
        let parsed = parse_frame(&frame).unwrap();
        assert!(alice.decapsulate(&parsed).is_some());
        assert!(!alice.accepts(&parsed));
    }

    #[test]
    fn non_ipv6_data_frames_are_ignored() {
        let path = DataPath::new(ALICE);
        let data = DataFrame::new(1, 0x0800, vec![0; 20]);
        let frame = build_data_frame(BOB, ALICE, 1, &data);
        let parsed = parse_frame(&frame).unwrap();
        assert!(path.decapsulate(&parsed).is_none());
    }
}
