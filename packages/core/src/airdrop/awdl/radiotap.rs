//! Minimal radiotap support for monitor-mode injection and reception.
//!
//! Frames written to a monitor interface must start with a radiotap header
//! that describes the transmit parameters; frames read from it start with one
//! that describes what the card measured. Only the fields AWDL needs are
//! decoded here (channel, rate, flags); the rest is skipped by length.

use crate::airdrop::error::{AirdropError, Result};

/// Radiotap field bit indices, from the radiotap specification.
const IEEE80211_RADIOTAP_FLAGS: usize = 1;
const IEEE80211_RADIOTAP_RATE: usize = 2;
const IEEE80211_RADIOTAP_CHANNEL: usize = 3;

/// `FCS` in the radiotap flags field: the frame includes its 4-byte FCS.
pub const FLAG_FCS: u8 = 0x10;
/// `BADFCS`: the card computed a bad checksum for the frame.
pub const FLAG_BAD_FCS: u8 = 0x40;

/// Length of the header `build` produces.
pub const HEADER_LEN: usize = 9;

/// Builds the header macOS uses for AWDL frames: a single 12 Mbit/s rate.
pub fn build(rate_500kbps: u8) -> [u8; HEADER_LEN] {
    let mut header = [0u8; HEADER_LEN];
    header[0] = 0; // version
    header[1] = 0; // pad
    header[2..4].copy_from_slice(&(HEADER_LEN as u16).to_le_bytes());
    header[4..8].copy_from_slice(&(1u32 << IEEE80211_RADIOTAP_RATE).to_le_bytes());
    header[8] = rate_500kbps;
    header
}

/// Reads the total header length, including the present bitmap words.
pub fn length(bytes: &[u8]) -> Result<usize> {
    if bytes.len() < 4 {
        return Err(AirdropError::Truncated {
            what: "radiotap header",
            need: 4,
            have: bytes.len(),
        });
    }
    let length = u16::from_le_bytes([bytes[2], bytes[3]]) as usize;
    if length < 8 || length > bytes.len() {
        return Err(AirdropError::Malformed {
            what: "radiotap header",
            reason: "length out of bounds",
        });
    }
    Ok(length)
}

/// Returns the frame body (the 802.11 frame) without the radiotap header.
pub fn payload(bytes: &[u8]) -> Result<&[u8]> {
    let length = length(bytes)?;
    Ok(&bytes[length..])
}

/// Radiotap present words, in the order they appear.
pub fn present_words(bytes: &[u8]) -> Result<Vec<u32>> {
    let mut words = Vec::with_capacity(1);
    let mut offset = 4;
    loop {
        if bytes.len() < offset + 4 {
            return Err(AirdropError::Truncated {
                what: "radiotap present bitmap",
                need: offset + 4,
                have: bytes.len(),
            });
        }
        let word = u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
        words.push(word);
        offset += 4;
        if word & (1 << 31) == 0 {
            return Ok(words);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelInfo {
    pub frequency_mhz: u16,
    pub flags: u16,
}

impl ChannelInfo {
    /// Converts the centre frequency to an 802.11 channel number.
    pub fn channel_number(self) -> Option<u8> {
        let frequency = self.frequency_mhz;
        let channel = match frequency {
            2484 => 14,
            2412..=2472 => (frequency - 2407) / 5,
            4910..=4980 => (frequency - 4000) / 5,
            5000..=5895 => (frequency - 5000) / 5,
            5955..=7115 => (frequency - 5950) / 5,
            _ => return None,
        };
        Some(channel as u8)
    }
}

/// Reads the channel field, if the header carries one.
pub fn channel(bytes: &[u8]) -> Option<ChannelInfo> {
    let (field, size) = field_offset(bytes, IEEE80211_RADIOTAP_CHANNEL)?;
    if size < 4 || bytes.len() < field + 4 {
        return None;
    }
    Some(ChannelInfo {
        frequency_mhz: u16::from_le_bytes([bytes[field], bytes[field + 1]]),
        flags: u16::from_le_bytes([bytes[field + 2], bytes[field + 3]]),
    })
}

/// Reads the radiotap flags byte, if the header carries one.
pub fn flags(bytes: &[u8]) -> Option<u8> {
    let (field, _) = field_offset(bytes, IEEE80211_RADIOTAP_FLAGS)?;
    bytes.get(field).copied()
}

/// Reads the transmit rate in 500 kbit/s units, if present.
pub fn rate_500kbps(bytes: &[u8]) -> Option<u8> {
    let (field, _) = field_offset(bytes, IEEE80211_RADIOTAP_RATE)?;
    bytes.get(field).copied()
}

/// Locates a field described by the first present word and returns its offset
/// and size. Fields after it are walked in bit order, honouring alignment.
fn field_offset(bytes: &[u8], wanted: usize) -> Option<(usize, usize)> {
    let present = present_words(bytes).ok()?;
    let mut offset = 4 + 4 * present.len();
    for (bit, entry) in FIELD_LAYOUT.iter().enumerate() {
        if present[0] & (1 << bit) == 0 {
            continue;
        }
        offset = align(offset, entry.align);
        if bit == wanted {
            return Some((offset, entry.size));
        }
        offset += entry.size;
    }
    None
}

fn align(offset: usize, alignment: usize) -> usize {
    if alignment <= 1 {
        offset
    } else {
        offset + (alignment - offset % alignment) % alignment
    }
}

struct FieldLayout {
    align: usize,
    size: usize,
}

const fn field(align: usize, size: usize) -> FieldLayout {
    FieldLayout { align, size }
}

/// Layout of the radiotap fields defined up to bit 30. A field whose size is
/// not fixed (vendor namespace, TLV) ends the walk, because the next offset
/// cannot be derived from the header alone.
const FIELD_LAYOUT: [FieldLayout; 31] = [
    field(8, 8),  // TSFT
    field(1, 1),  // flags
    field(1, 1),  // rate
    field(2, 4),  // channel
    field(2, 2),  // FHSS
    field(1, 1),  // dBm antenna signal
    field(1, 1),  // dBm antenna noise
    field(2, 2),  // lock quality
    field(2, 2),  // TX attenuation
    field(2, 2),  // dB TX attenuation
    field(1, 1),  // dBm TX power
    field(1, 1),  // antenna
    field(1, 1),  // dB antenna signal
    field(1, 1),  // dB antenna noise
    field(2, 2),  // RX flags
    field(2, 2),  // TX flags
    field(1, 1),  // RTS retries
    field(1, 1),  // data retries
    field(4, 8),  // XChannel
    field(1, 3),  // MCS
    field(4, 8),  // A-MPDU status
    field(2, 12), // VHT
    field(8, 12), // timestamp
    field(2, 12), // HE
    field(2, 12), // HE-MU
    field(2, 6),  // HE-MU other user
    field(1, 1),  // zero-length PSDU
    field(4, 4),  // L-SIG
    field(4, 0),  // TLV: variable, ends the walk
    field(2, 0),  // radiotap namespace: variable
    field(2, 0),  // vendor namespace: variable
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_header_is_a_single_rate_field() {
        let header = build(24);
        assert_eq!(header[0], 0);
        assert_eq!(u16::from_le_bytes([header[2], header[3]]), 9);
        assert_eq!(u32::from_le_bytes(header[4..8].try_into().unwrap()), 0b100);
        assert_eq!(rate_500kbps(&header), Some(24));
        assert_eq!(length(&header).unwrap(), 9);
    }

    #[test]
    fn channel_field_is_located_after_aligned_tsft() {
        // version, pad, len, present: TSFT | FLAGS | RATE | CHANNEL
        let mut header = vec![0, 0, 0, 0, 0, 0, 0, 0];
        let present: u32 = (1 << 0) | (1 << 1) | (1 << 2) | (1 << 3);
        header[4..8].copy_from_slice(&present.to_le_bytes());
        // TSFT starts at offset 8 and is 8 bytes; flags at 16, rate at 17,
        // channel is aligned to 2 so it starts at 18.
        header.extend_from_slice(&0u64.to_le_bytes());
        header.push(0); // flags
        header.push(24); // rate
        header.extend_from_slice(&2412u16.to_le_bytes());
        header.extend_from_slice(&0x00a0u16.to_le_bytes());
        let total = header.len() as u16;
        header[2..4].copy_from_slice(&total.to_le_bytes());

        let info = channel(&header).unwrap();
        assert_eq!(info.frequency_mhz, 2412);
        assert_eq!(info.channel_number(), Some(1));
        assert_eq!(flags(&header), Some(0));
        assert_eq!(rate_500kbps(&header), Some(24));
        assert_eq!(length(&header).unwrap(), header.len());
    }

    #[test]
    fn frequency_to_channel_covers_all_bands() {
        assert_eq!(
            ChannelInfo {
                frequency_mhz: 2437,
                flags: 0
            }
            .channel_number(),
            Some(6)
        );
        assert_eq!(
            ChannelInfo {
                frequency_mhz: 2484,
                flags: 0
            }
            .channel_number(),
            Some(14)
        );
        assert_eq!(
            ChannelInfo {
                frequency_mhz: 5220,
                flags: 0
            }
            .channel_number(),
            Some(44)
        );
        assert_eq!(
            ChannelInfo {
                frequency_mhz: 5745,
                flags: 0
            }
            .channel_number(),
            Some(149)
        );
        assert_eq!(
            ChannelInfo {
                frequency_mhz: 5180,
                flags: 0
            }
            .channel_number(),
            Some(36)
        );
        assert_eq!(
            ChannelInfo {
                frequency_mhz: 100,
                flags: 0
            }
            .channel_number(),
            None
        );
    }

    #[test]
    fn malformed_headers_are_rejected() {
        assert!(length(&[0, 0]).is_err());
        assert!(length(&[0, 0, 2, 0]).is_err());
    }
}
