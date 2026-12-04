//! AWDL wire format: 802.11 action and data frames plus their TLVs.
//!
//! AWDL rides on 802.11 management action frames (category 127, vendor
//! specific) with the Apple OUI and an inner TLV list, and on 802.11 data
//! frames carrying an LLC/SNAP header, a small AWDL data header and an IP
//! packet. The layouts implemented here follow the publicly documented AWDL
//! format (see the module README for provenance).

use crate::airdrop::awdl::mac::MacAddr;
use crate::airdrop::error::{AirdropError, Result};

/// IEEE 802.11 category for vendor-specific action frames.
pub const VENDOR_SPECIFIC_CATEGORY: u8 = 127;
/// Apple's OUI, used both for AWDL action frames and for the LLC/SNAP header.
pub const AWDL_OUI: [u8; 3] = [0x00, 0x17, 0xf2];
/// The `type` byte that marks an AWDL action frame.
pub const AWDL_TYPE: u8 = 8;
/// AWDL 1.0, encoded as `major << 4 | minor`.
pub const AWDL_VERSION: u8 = 0x10;
/// BSSID every AWDL frame carries in `addr3`.
pub const AWDL_BSSID: MacAddr = MacAddr([0x00, 0x25, 0x00, 0xff, 0x94, 0x73]);
/// First half of the AWDL data header; little-endian on the wire.
pub const DATA_HEAD: u16 = 0x0403;
/// LLC/SNAP protocol identifier AWDL data frames use.
pub const LLC_PROTOCOL_ID: u16 = 0x0800;
/// Ethertype of the IP packet carried by a data frame.
pub const ETHERTYPE_IPV6: u16 = 0x86dd;

pub const FTYPE_MGMT: u16 = 0x0000;
pub const STYPE_ACTION: u16 = 0x00d0;
pub const FTYPE_DATA: u16 = 0x0008;
pub const STYPE_DATA: u16 = 0x0000;
pub const IEEE80211_HEADER_LEN: usize = 24;
const LLC_HEADER_LEN: usize = 8;
const DATA_HEADER_LEN: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionSubtype {
    /// Periodic synchronization frame.
    Psf,
    /// Master indication frame.
    Mif,
}

impl ActionSubtype {
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Psf),
            3 => Some(Self::Mif),
            _ => None,
        }
    }

    pub fn as_u8(self) -> u8 {
        match self {
            Self::Psf => 0,
            Self::Mif => 3,
        }
    }
}

/// A parsed AWDL action frame body (everything after the 802.11 header).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionFrame {
    pub subtype: ActionSubtype,
    pub version: u8,
    /// Transmit timestamp in microseconds, as observed by the sender.
    pub phy_tx: u32,
    /// Target transmit timestamp in microseconds.
    pub target_tx: u32,
    pub tlvs: Vec<Tlv>,
}

impl ActionFrame {
    pub fn new(subtype: ActionSubtype, phy_tx: u32) -> Self {
        Self {
            subtype,
            version: AWDL_VERSION,
            phy_tx,
            target_tx: phy_tx,
            tlvs: Vec::new(),
        }
    }

    pub fn with_tlvs(subtype: ActionSubtype, phy_tx: u32, tlvs: Vec<Tlv>) -> Self {
        Self {
            subtype,
            version: AWDL_VERSION,
            phy_tx,
            target_tx: phy_tx,
            tlvs,
        }
    }

    pub fn tlv(&self, kind: TlvKind) -> Option<&Tlv> {
        self.tlvs.iter().find(|tlv| tlv.kind() == kind)
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(96);
        out.push(VENDOR_SPECIFIC_CATEGORY);
        out.extend_from_slice(&AWDL_OUI);
        out.push(AWDL_TYPE);
        out.push(self.version);
        out.push(self.subtype.as_u8());
        out.push(0);
        out.extend_from_slice(&self.phy_tx.to_le_bytes());
        out.extend_from_slice(&self.target_tx.to_le_bytes());
        for tlv in &self.tlvs {
            tlv.encode(&mut out);
        }
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(bytes);
        let category = reader.u8("action category")?;
        if category != VENDOR_SPECIFIC_CATEGORY {
            return Err(AirdropError::Unsupported {
                what: "802.11 action category",
                value: category.to_string(),
            });
        }
        let oui = reader.array::<3>("AWDL OUI")?;
        if oui != AWDL_OUI {
            return Err(AirdropError::Unsupported {
                what: "action OUI",
                value: format!("{:02x?}", oui),
            });
        }
        let kind = reader.u8("action type")?;
        if kind != AWDL_TYPE {
            return Err(AirdropError::Unsupported {
                what: "action type",
                value: kind.to_string(),
            });
        }
        let version = reader.u8("AWDL version")?;
        if version >> 4 != 1 {
            return Err(AirdropError::Unsupported {
                what: "AWDL version",
                value: format!("{}.{}", version >> 4, version & 0x0f),
            });
        }
        let subtype = reader.u8("action subtype")?;
        let subtype = ActionSubtype::from_u8(subtype).ok_or(AirdropError::Unsupported {
            what: "action subtype",
            value: subtype.to_string(),
        })?;
        let _reserved = reader.u8("action reserved")?;
        let phy_tx = reader.u32_le("phy_tx")?;
        let target_tx = reader.u32_le("target_tx")?;

        let mut tlvs = Vec::new();
        while reader.remaining() > 0 {
            let kind = reader.u8("TLV type")?;
            let length = reader.u16_le("TLV length")? as usize;
            let value = reader.take(length, "TLV value")?;
            tlvs.push(Tlv::decode(kind, value)?);
        }

        Ok(Self {
            subtype,
            version,
            phy_tx,
            target_tx,
            tlvs,
        })
    }
}

/// The AWDL data header and its payload, as carried by an 802.11 data frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataFrame {
    pub seq: u16,
    pub ethertype: u16,
    pub payload: Vec<u8>,
}

impl DataFrame {
    pub fn new(seq: u16, ethertype: u16, payload: Vec<u8>) -> Self {
        Self {
            seq,
            ethertype,
            payload,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(DATA_HEADER_LEN + self.payload.len());
        out.extend_from_slice(&DATA_HEAD.to_le_bytes());
        out.extend_from_slice(&self.seq.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&self.ethertype.to_be_bytes());
        out.extend_from_slice(&self.payload);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(bytes);
        let head = reader.u16_le("AWDL data head")?;
        if head != DATA_HEAD {
            return Err(AirdropError::Malformed {
                what: "AWDL data header",
                reason: "unexpected magic",
            });
        }
        let seq = reader.u16_le("AWDL data sequence")?;
        let _pad = reader.u16_le("AWDL data padding")?;
        let ethertype = reader.u16_be("AWDL data ethertype")?;
        Ok(Self {
            seq,
            ethertype,
            payload: reader.rest().to_vec(),
        })
    }
}

/// `start_le_bytes` is a tiny helper so the constant reads as a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TlvKind {
    SyncParameters,
    ChannelSequence,
    ElectionParameters,
    ElectionParametersV2,
    ServiceParameters,
    EnhancedDataRateCapabilities,
    DataPathState,
    Arpa,
    Version,
    Unknown(u8),
}

impl TlvKind {
    pub fn as_u8(self) -> u8 {
        match self {
            Self::SyncParameters => 4,
            Self::ElectionParameters => 5,
            Self::ServiceParameters => 6,
            Self::EnhancedDataRateCapabilities => 7,
            Self::DataPathState => 12,
            Self::Arpa => 16,
            Self::ChannelSequence => 18,
            Self::Version => 21,
            Self::ElectionParametersV2 => 24,
            Self::Unknown(kind) => kind,
        }
    }

    fn from_u8(kind: u8) -> Self {
        match kind {
            4 => Self::SyncParameters,
            5 => Self::ElectionParameters,
            6 => Self::ServiceParameters,
            7 => Self::EnhancedDataRateCapabilities,
            12 => Self::DataPathState,
            16 => Self::Arpa,
            18 => Self::ChannelSequence,
            21 => Self::Version,
            24 => Self::ElectionParametersV2,
            other => Self::Unknown(other),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tlv {
    SyncParameters(SyncParameters),
    ChannelSequence(ChannelSequence),
    ElectionParameters(ElectionParameters),
    ElectionParametersV2(ElectionParametersV2),
    ServiceParameters(ServiceParameters),
    EnhancedDataRateCapabilities(EnhancedDataRateCapabilities),
    DataPathState(DataPathState),
    Arpa(Arpa),
    Version(VersionInfo),
    Unknown { kind: u8, value: Vec<u8> },
}

impl Tlv {
    pub fn kind(&self) -> TlvKind {
        match self {
            Self::SyncParameters(_) => TlvKind::SyncParameters,
            Self::ChannelSequence(_) => TlvKind::ChannelSequence,
            Self::ElectionParameters(_) => TlvKind::ElectionParameters,
            Self::ElectionParametersV2(_) => TlvKind::ElectionParametersV2,
            Self::ServiceParameters(_) => TlvKind::ServiceParameters,
            Self::EnhancedDataRateCapabilities(_) => TlvKind::EnhancedDataRateCapabilities,
            Self::DataPathState(_) => TlvKind::DataPathState,
            Self::Arpa(_) => TlvKind::Arpa,
            Self::Version(_) => TlvKind::Version,
            Self::Unknown { kind, .. } => TlvKind::Unknown(*kind),
        }
    }

    fn encode(&self, out: &mut Vec<u8>) {
        let (kind, value) = match self {
            Self::SyncParameters(params) => (TlvKind::SyncParameters, params.encode()),
            Self::ChannelSequence(sequence) => (TlvKind::ChannelSequence, sequence.encode_padded()),
            Self::ElectionParameters(params) => (TlvKind::ElectionParameters, params.encode()),
            Self::ElectionParametersV2(params) => (TlvKind::ElectionParametersV2, params.encode()),
            Self::ServiceParameters(params) => (TlvKind::ServiceParameters, params.encode()),
            Self::EnhancedDataRateCapabilities(caps) => {
                (TlvKind::EnhancedDataRateCapabilities, caps.encode())
            }
            Self::DataPathState(state) => (TlvKind::DataPathState, state.encode()),
            Self::Arpa(arpa) => (TlvKind::Arpa, arpa.encode()),
            Self::Version(version) => (TlvKind::Version, version.encode()),
            Self::Unknown { kind, value } => (TlvKind::Unknown(*kind), value.clone()),
        };
        out.push(kind.as_u8());
        out.extend_from_slice(&(value.len() as u16).to_le_bytes());
        out.extend_from_slice(&value);
    }

    fn decode(kind: u8, value: &[u8]) -> Result<Self> {
        Ok(match TlvKind::from_u8(kind) {
            TlvKind::SyncParameters => Self::SyncParameters(SyncParameters::decode(value)?),
            TlvKind::ChannelSequence => Self::ChannelSequence(ChannelSequence::decode(value)?),
            TlvKind::ElectionParameters => {
                Self::ElectionParameters(ElectionParameters::decode(value)?)
            }
            TlvKind::ElectionParametersV2 => {
                Self::ElectionParametersV2(ElectionParametersV2::decode(value)?)
            }
            TlvKind::ServiceParameters => {
                Self::ServiceParameters(ServiceParameters::decode(value)?)
            }
            TlvKind::EnhancedDataRateCapabilities => {
                Self::EnhancedDataRateCapabilities(EnhancedDataRateCapabilities::decode(value)?)
            }
            TlvKind::DataPathState => Self::DataPathState(DataPathState::decode(value)?),
            TlvKind::Arpa => Self::Arpa(Arpa::decode(value)?),
            TlvKind::Version => Self::Version(VersionInfo::decode(value)?),
            TlvKind::Unknown(other) => Self::Unknown {
                kind: other,
                value: value.to_vec(),
            },
        })
    }
}

/// The channel sequence AWDL nodes follow. Every slot is one availability
/// window; the sequence repeats every 16 slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelSequence {
    pub encoding: ChannelEncoding,
    pub duplicate_count: u8,
    pub step_count: u8,
    pub fill_channel: u16,
    pub channels: Vec<Channel>,
}

impl Default for ChannelSequence {
    fn default() -> Self {
        // The sequence macOS and iOS use by default: eight slots on 149, then
        // eight on 6. Both are social channels, so no DFS is involved.
        let mut channels = vec![Channel::opclass(149, 0x80); 8];
        channels.extend(vec![Channel::opclass(6, 0x51); 8]);
        Self {
            encoding: ChannelEncoding::OpClass,
            duplicate_count: 0,
            step_count: 3,
            fill_channel: 0xffff,
            channels,
        }
    }
}

impl ChannelSequence {
    pub const SLOTS: usize = 16;

    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(6 + self.channels.len() * 2);
        out.push((self.channels.len().saturating_sub(1)) as u8);
        out.push(self.encoding.as_u8());
        out.push(self.duplicate_count);
        out.push(self.step_count);
        out.extend_from_slice(&self.fill_channel.to_le_bytes());
        for channel in &self.channels {
            out.extend_from_slice(&channel.encode(self.encoding));
        }
        out
    }

    fn encode_padded(&self) -> Vec<u8> {
        let mut out = self.encode();
        // The standalone channel sequence TLV is padded so that the type and
        // length bytes plus the value end on a 4-byte boundary.
        while !(out.len() + 3).is_multiple_of(4) {
            out.push(0);
        }
        out
    }

    fn decode(value: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(value);
        let count = reader.u8("channel sequence count")? as usize;
        let encoding = ChannelEncoding::from_u8(reader.u8("channel sequence encoding")?)?;
        let duplicate_count = reader.u8("channel sequence duplicate count")?;
        let step_count = reader.u8("channel sequence step count")?;
        let fill_channel = reader.u16_le("channel sequence fill channel")?;
        let mut channels = Vec::with_capacity(count + 1);
        for _ in 0..=count {
            channels.push(Channel::decode(&mut reader, encoding)?);
        }
        Ok(Self {
            encoding,
            duplicate_count,
            step_count,
            fill_channel,
            channels,
        })
    }

    pub fn channel_at(&self, slot: usize) -> Option<Channel> {
        if self.channels.is_empty() {
            return None;
        }
        self.channels.get(slot % self.channels.len()).copied()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelEncoding {
    Simple,
    Legacy,
    OpClass,
}

impl ChannelEncoding {
    pub fn as_u8(self) -> u8 {
        match self {
            Self::Simple => 0,
            Self::Legacy => 1,
            Self::OpClass => 3,
        }
    }

    fn from_u8(value: u8) -> Result<Self> {
        match value {
            0 => Ok(Self::Simple),
            1 => Ok(Self::Legacy),
            3 => Ok(Self::OpClass),
            other => Err(AirdropError::Unsupported {
                what: "channel sequence encoding",
                value: other.to_string(),
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Channel {
    pub number: u8,
    pub opclass: u8,
}

impl Channel {
    pub const fn opclass(number: u8, opclass: u8) -> Self {
        Self { number, opclass }
    }

    pub const fn simple(number: u8) -> Self {
        Self { number, opclass: 0 }
    }

    fn encode(self, encoding: ChannelEncoding) -> Vec<u8> {
        match encoding {
            ChannelEncoding::Simple => vec![self.number],
            ChannelEncoding::Legacy => vec![self.opclass, self.number],
            ChannelEncoding::OpClass => vec![self.number, self.opclass],
        }
    }

    fn decode(reader: &mut Reader<'_>, encoding: ChannelEncoding) -> Result<Self> {
        let what = "channel sequence entry";
        Ok(match encoding {
            ChannelEncoding::Simple => Self::simple(reader.u8(what)?),
            ChannelEncoding::Legacy => {
                let opclass = reader.u8(what)?;
                let number = reader.u8(what)?;
                Self { number, opclass }
            }
            ChannelEncoding::OpClass => {
                let number = reader.u8(what)?;
                let opclass = reader.u8(what)?;
                Self { number, opclass }
            }
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncParameters {
    pub next_aw_channel: u8,
    /// Time units until the next availability window.
    pub tx_down_counter: u16,
    pub master_channel: u8,
    pub guard_time: u8,
    pub aw_period: u16,
    pub af_period: u16,
    pub flags: u16,
    pub aw_ext_length: u16,
    pub aw_com_length: u16,
    pub remaining_aw_length: u16,
    pub min_ext: u8,
    pub max_ext_multicast: u8,
    pub max_ext_unicast: u8,
    pub max_ext_af: u8,
    pub master_addr: MacAddr,
    pub presence_mode: u8,
    pub reserved: u8,
    pub next_aw_seq: u16,
    pub ap_alignment: u16,
    pub channel_sequence: ChannelSequence,
}

impl SyncParameters {
    /// The values macOS advertises for a node that is always available.
    pub fn new(master_addr: MacAddr, next_aw_channel: u8) -> Self {
        Self {
            next_aw_channel,
            tx_down_counter: 0,
            master_channel: next_aw_channel,
            guard_time: 0,
            aw_period: 16,
            af_period: 100,
            flags: 0x1800,
            aw_ext_length: 16,
            aw_com_length: 16,
            remaining_aw_length: 0,
            min_ext: 3,
            max_ext_multicast: 3,
            max_ext_unicast: 3,
            max_ext_af: 3,
            master_addr,
            presence_mode: 4,
            reserved: 0,
            next_aw_seq: 0,
            ap_alignment: 0,
            channel_sequence: ChannelSequence::default(),
        }
    }

    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(73);
        out.push(self.next_aw_channel);
        out.extend_from_slice(&self.tx_down_counter.to_le_bytes());
        out.push(self.master_channel);
        out.push(self.guard_time);
        out.extend_from_slice(&self.aw_period.to_le_bytes());
        out.extend_from_slice(&self.af_period.to_le_bytes());
        out.extend_from_slice(&self.flags.to_le_bytes());
        out.extend_from_slice(&self.aw_ext_length.to_le_bytes());
        out.extend_from_slice(&self.aw_com_length.to_le_bytes());
        out.extend_from_slice(&self.remaining_aw_length.to_le_bytes());
        out.push(self.min_ext);
        out.push(self.max_ext_multicast);
        out.push(self.max_ext_unicast);
        out.push(self.max_ext_af);
        out.extend_from_slice(&self.master_addr.0);
        out.push(self.presence_mode);
        out.push(self.reserved);
        out.extend_from_slice(&self.next_aw_seq.to_le_bytes());
        out.extend_from_slice(&self.ap_alignment.to_le_bytes());
        out.extend_from_slice(&self.channel_sequence.encode());
        out.extend_from_slice(&[0, 0]);
        out
    }

    fn decode(value: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(value);
        let next_aw_channel = reader.u8("sync next AW channel")?;
        let tx_down_counter = reader.u16_le("sync down counter")?;
        let master_channel = reader.u8("sync master channel")?;
        let guard_time = reader.u8("sync guard time")?;
        let aw_period = reader.u16_le("sync AW period")?;
        let af_period = reader.u16_le("sync AF period")?;
        let flags = reader.u16_le("sync flags")?;
        let aw_ext_length = reader.u16_le("sync extended AW length")?;
        let aw_com_length = reader.u16_le("sync regular AW length")?;
        let remaining_aw_length = reader.u16_le("sync remaining AW length")?;
        let min_ext = reader.u8("sync minimum extension")?;
        let max_ext_multicast = reader.u8("sync multicast extension")?;
        let max_ext_unicast = reader.u8("sync unicast extension")?;
        let max_ext_af = reader.u8("sync action frame extension")?;
        let master_addr = reader.mac("sync master address")?;
        let presence_mode = reader.u8("sync presence mode")?;
        let reserved = reader.u8("sync reserved")?;
        let next_aw_seq = reader.u16_le("sync next AW sequence")?;
        let ap_alignment = reader.u16_le("sync AP alignment")?;
        let channel_sequence = ChannelSequence::decode(reader.rest())?;
        Ok(Self {
            next_aw_channel,
            tx_down_counter,
            master_channel,
            guard_time,
            aw_period,
            af_period,
            flags,
            aw_ext_length,
            aw_com_length,
            remaining_aw_length,
            min_ext,
            max_ext_multicast,
            max_ext_unicast,
            max_ext_af,
            master_addr,
            presence_mode,
            reserved,
            next_aw_seq,
            ap_alignment,
            channel_sequence,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElectionParameters {
    pub flags: u8,
    pub id: u16,
    pub distance_to_master: u8,
    pub unknown: u8,
    pub top_master: MacAddr,
    pub top_master_metric: u32,
    pub self_metric: u32,
}

impl ElectionParameters {
    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(21);
        out.push(self.flags);
        out.extend_from_slice(&self.id.to_le_bytes());
        out.push(self.distance_to_master);
        out.push(self.unknown);
        out.extend_from_slice(&self.top_master.0);
        out.extend_from_slice(&self.top_master_metric.to_le_bytes());
        out.extend_from_slice(&self.self_metric.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out
    }

    fn decode(value: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(value);
        Ok(Self {
            flags: reader.u8("election flags")?,
            id: reader.u16_le("election id")?,
            distance_to_master: reader.u8("election distance to master")?,
            unknown: reader.u8("election unknown")?,
            top_master: reader.mac("election top master")?,
            top_master_metric: reader.u32_le("election top master metric")?,
            self_metric: reader.u32_le("election self metric")?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElectionParametersV2 {
    pub master: MacAddr,
    pub sync: MacAddr,
    pub master_counter: u32,
    pub distance_to_master: u32,
    pub master_metric: u32,
    pub self_metric: u32,
    pub unknown: u32,
    pub reserved: u32,
    pub self_counter: u32,
}

impl ElectionParametersV2 {
    pub fn new(master: MacAddr, sync: MacAddr) -> Self {
        Self {
            master,
            sync,
            master_counter: 0,
            distance_to_master: 0,
            master_metric: 60,
            self_metric: 60,
            unknown: 0,
            reserved: 0,
            self_counter: 0,
        }
    }

    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(40);
        out.extend_from_slice(&self.master.0);
        out.extend_from_slice(&self.sync.0);
        out.extend_from_slice(&self.master_counter.to_le_bytes());
        out.extend_from_slice(&self.distance_to_master.to_le_bytes());
        out.extend_from_slice(&self.master_metric.to_le_bytes());
        out.extend_from_slice(&self.self_metric.to_le_bytes());
        out.extend_from_slice(&self.unknown.to_le_bytes());
        out.extend_from_slice(&self.reserved.to_le_bytes());
        out.extend_from_slice(&self.self_counter.to_le_bytes());
        out
    }

    fn decode(value: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(value);
        Ok(Self {
            master: reader.mac("election v2 master")?,
            sync: reader.mac("election v2 sync")?,
            master_counter: reader.u32_le("election v2 master counter")?,
            distance_to_master: reader.u32_le("election v2 distance to master")?,
            master_metric: reader.u32_le("election v2 master metric")?,
            self_metric: reader.u32_le("election v2 self metric")?,
            unknown: reader.u32_le("election v2 unknown")?,
            reserved: reader.u32_le("election v2 reserved")?,
            self_counter: reader.u32_le("election v2 self counter")?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServiceParameters {
    pub unknown: [u8; 3],
    pub sui: u16,
    pub bitmask: u32,
}

impl ServiceParameters {
    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(9);
        out.extend_from_slice(&self.unknown);
        out.extend_from_slice(&self.sui.to_le_bytes());
        out.extend_from_slice(&self.bitmask.to_le_bytes());
        out
    }

    fn decode(value: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(value);
        Ok(Self {
            unknown: reader.array::<3>("service parameters")?,
            sui: reader.u16_le("service SUI")?,
            bitmask: reader.u32_le("service bitmask")?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnhancedDataRateCapabilities {
    pub unknown: u16,
    pub ht_capabilities: u16,
    pub ampdu_parameters: u8,
    pub rx_mcs: u8,
    pub unknown2: u16,
}

impl Default for EnhancedDataRateCapabilities {
    fn default() -> Self {
        Self {
            unknown: 0,
            ht_capabilities: 0x11ce,
            ampdu_parameters: 0x1b,
            rx_mcs: 0xff,
            unknown2: 0,
        }
    }
}

impl EnhancedDataRateCapabilities {
    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8);
        out.extend_from_slice(&self.unknown.to_le_bytes());
        out.extend_from_slice(&self.ht_capabilities.to_le_bytes());
        out.push(self.ampdu_parameters);
        out.push(self.rx_mcs);
        out.extend_from_slice(&self.unknown2.to_le_bytes());
        out
    }

    fn decode(value: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(value);
        Ok(Self {
            unknown: reader.u16_le("HT capabilities unknown")?,
            ht_capabilities: reader.u16_le("HT capabilities")?,
            ampdu_parameters: reader.u8("A-MPDU parameters")?,
            rx_mcs: reader.u8("RX MCS")?,
            unknown2: reader.u16_le("HT capabilities trailing")?,
        })
    }
}

/// Data path state TLV. The flag bits decide which fields follow, so the
/// payload is kept verbatim and the known fields are parsed on demand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataPathState {
    pub flags: u16,
    pub payload: Vec<u8>,
}

impl DataPathState {
    pub const FLAG_COUNTRY_CODE: u16 = 0x0100;
    pub const FLAG_SOCIAL_CHANNEL_MAP: u16 = 0x0200;
    pub const FLAG_INFRA_INFO: u16 = 0x0001;
    pub const FLAG_INFRA_ADDRESS: u16 = 0x0002;
    pub const FLAG_AWDL_ADDRESS: u16 = 0x0004;
    /// The flag set macOS uses in its periodic frames.
    pub const DEFAULT_FLAGS: u16 = 0x8f24;

    /// Builds the fixed layout macOS sends: country code, social channels and
    /// the AWDL address.
    pub fn new(awdl_addr: MacAddr, social_channels: u16) -> Self {
        let mut payload = Vec::with_capacity(13);
        payload.extend_from_slice(b"X0\0");
        payload.extend_from_slice(&social_channels.to_le_bytes());
        payload.extend_from_slice(&awdl_addr.0);
        payload.extend_from_slice(&0u16.to_le_bytes());
        Self {
            flags: Self::DEFAULT_FLAGS,
            payload,
        }
    }

    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(2 + self.payload.len());
        out.extend_from_slice(&self.flags.to_le_bytes());
        out.extend_from_slice(&self.payload);
        out
    }

    fn decode(value: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(value);
        let flags = reader.u16_le("data path flags")?;
        Ok(Self {
            flags,
            payload: reader.rest().to_vec(),
        })
    }

    pub fn awdl_address(&self) -> Option<MacAddr> {
        let mut reader = Reader::new(&self.payload);
        if self.flags & Self::FLAG_COUNTRY_CODE != 0 {
            reader.take(3, "data path country code").ok()?;
        }
        if self.flags & Self::FLAG_SOCIAL_CHANNEL_MAP != 0 {
            reader.take(2, "data path social channels").ok()?;
        }
        if self.flags & Self::FLAG_INFRA_INFO != 0 {
            reader.take(8, "data path infrastructure info").ok()?;
        }
        if self.flags & Self::FLAG_INFRA_ADDRESS != 0 {
            reader.take(6, "data path infrastructure address").ok()?;
        }
        if self.flags & Self::FLAG_AWDL_ADDRESS != 0 {
            reader.mac("data path AWDL address").ok()
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arpa {
    pub flags: u8,
    pub name: String,
}

impl Arpa {
    /// The `.local` suffix AWDL appends to the host name.
    pub const LOCAL_SUFFIX: u16 = 0xc00c;

    pub fn new(name: impl Into<String>) -> Self {
        Self {
            flags: 3,
            name: name.into(),
        }
    }

    fn encode(&self) -> Vec<u8> {
        let name = self.name.as_bytes();
        let mut out = Vec::with_capacity(4 + name.len());
        out.push(self.flags);
        out.push(name.len() as u8);
        out.extend_from_slice(name);
        out.extend_from_slice(&Self::LOCAL_SUFFIX.to_be_bytes());
        out
    }

    fn decode(value: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(value);
        let flags = reader.u8("ARPA flags")?;
        let length = reader.u8("ARPA name length")? as usize;
        let name = reader.take(length, "ARPA name")?;
        let name = std::str::from_utf8(name)
            .map_err(|_| AirdropError::Malformed {
                what: "ARPA name",
                reason: "not UTF-8",
            })?
            .to_owned();
        Ok(Self { flags, name })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VersionInfo {
    pub version: u8,
    pub device_class: u8,
}

impl VersionInfo {
    pub const DEVCLASS_MACOS: u8 = 1;
    pub const DEVCLASS_IOS: u8 = 2;
    pub const DEVCLASS_TVOS: u8 = 8;

    pub fn new(device_class: u8) -> Self {
        Self {
            version: AWDL_VERSION,
            device_class,
        }
    }

    fn encode(self) -> Vec<u8> {
        vec![self.version, self.device_class]
    }

    fn decode(value: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(value);
        Ok(Self {
            version: reader.u8("version")?,
            device_class: reader.u8("device class")?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ieee80211Header {
    pub frame_control: u16,
    pub duration: u16,
    pub addr1: MacAddr,
    pub addr2: MacAddr,
    pub addr3: MacAddr,
    pub seq_ctrl: u16,
}
impl Ieee80211Header {
    pub fn is_action(&self) -> bool {
        self.frame_control & 0x00fc == FTYPE_MGMT | STYPE_ACTION
    }

    pub fn is_data(&self) -> bool {
        self.frame_control & 0x00fc == FTYPE_DATA | STYPE_DATA
    }

    pub fn encode(&self) -> [u8; IEEE80211_HEADER_LEN] {
        let mut out = [0u8; IEEE80211_HEADER_LEN];
        out[0..2].copy_from_slice(&self.frame_control.to_le_bytes());
        out[2..4].copy_from_slice(&self.duration.to_le_bytes());
        out[4..10].copy_from_slice(&self.addr1.0);
        out[10..16].copy_from_slice(&self.addr2.0);
        out[16..22].copy_from_slice(&self.addr3.0);
        out[22..24].copy_from_slice(&self.seq_ctrl.to_le_bytes());
        out
    }

    fn decode(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(bytes);
        Ok(Self {
            frame_control: reader.u16_le("802.11 frame control")?,
            duration: reader.u16_le("802.11 duration")?,
            addr1: reader.mac("802.11 addr1")?,
            addr2: reader.mac("802.11 addr2")?,
            addr3: reader.mac("802.11 addr3")?,
            seq_ctrl: reader.u16_le("802.11 sequence control")?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedFrame {
    Action {
        header: Ieee80211Header,
        action: ActionFrame,
    },
    Data {
        header: Ieee80211Header,
        data: DataFrame,
    },
    Other(Ieee80211Header),
}

impl ParsedFrame {
    pub fn header(&self) -> &Ieee80211Header {
        match self {
            Self::Action { header, .. } | Self::Data { header, .. } | Self::Other(header) => header,
        }
    }
}

/// Builds an 802.11 action frame carrying an AWDL action body.
pub fn build_action_frame(src: MacAddr, dst: MacAddr, seq: u16, action: &ActionFrame) -> Vec<u8> {
    let header = Ieee80211Header {
        frame_control: FTYPE_MGMT | STYPE_ACTION,
        duration: 0,
        addr1: dst,
        addr2: src,
        addr3: AWDL_BSSID,
        seq_ctrl: (seq & 0x0fff) << 4,
    };
    let body = action.encode();
    let mut out = Vec::with_capacity(IEEE80211_HEADER_LEN + body.len());
    out.extend_from_slice(&header.encode());
    out.extend_from_slice(&body);
    out
}

/// Builds an 802.11 data frame carrying an AWDL data frame.
pub fn build_data_frame(src: MacAddr, dst: MacAddr, seq: u16, data: &DataFrame) -> Vec<u8> {
    let header = Ieee80211Header {
        frame_control: FTYPE_DATA | STYPE_DATA,
        duration: 0,
        addr1: dst,
        addr2: src,
        addr3: AWDL_BSSID,
        seq_ctrl: (seq & 0x0fff) << 4,
    };
    let mut out = Vec::with_capacity(IEEE80211_HEADER_LEN + LLC_HEADER_LEN + DATA_HEADER_LEN);
    out.extend_from_slice(&header.encode());
    out.extend_from_slice(&[0xaa, 0xaa, 0x03]);
    out.extend_from_slice(&AWDL_OUI);
    out.extend_from_slice(&LLC_PROTOCOL_ID.to_be_bytes());
    out.extend_from_slice(&data.encode());
    out
}

/// Parses an 802.11 frame (radiotap already stripped).
pub fn parse_frame(bytes: &[u8]) -> Result<ParsedFrame> {
    let header = Ieee80211Header::decode(bytes)?;
    let body = &bytes[IEEE80211_HEADER_LEN..];
    if header.is_action() {
        Ok(ParsedFrame::Action {
            header,
            action: ActionFrame::decode(body)?,
        })
    } else if header.is_data() {
        if body.len() < LLC_HEADER_LEN || body[..3] != [0xaa, 0xaa, 0x03] {
            return Ok(ParsedFrame::Other(header));
        }
        if body[3..6] != AWDL_OUI {
            return Ok(ParsedFrame::Other(header));
        }
        let protocol = u16::from_be_bytes([body[6], body[7]]);
        if protocol != LLC_PROTOCOL_ID {
            return Ok(ParsedFrame::Other(header));
        }
        Ok(ParsedFrame::Data {
            header,
            data: DataFrame::decode(&body[LLC_HEADER_LEN..])?,
        })
    } else {
        Ok(ParsedFrame::Other(header))
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len() - self.offset
    }

    fn rest(&self) -> &'a [u8] {
        &self.bytes[self.offset..]
    }

    fn take(&mut self, length: usize, what: &'static str) -> Result<&'a [u8]> {
        if self.remaining() < length {
            return Err(AirdropError::Truncated {
                what,
                need: length,
                have: self.remaining(),
            });
        }
        let slice = &self.bytes[self.offset..self.offset + length];
        self.offset += length;
        Ok(slice)
    }

    fn array<const N: usize>(&mut self, what: &'static str) -> Result<[u8; N]> {
        let slice = self.take(N, what)?;
        let mut out = [0u8; N];
        out.copy_from_slice(slice);
        Ok(out)
    }

    fn u8(&mut self, what: &'static str) -> Result<u8> {
        Ok(self.take(1, what)?[0])
    }

    fn u16_le(&mut self, what: &'static str) -> Result<u16> {
        Ok(u16::from_le_bytes(self.array::<2>(what)?))
    }

    fn u16_be(&mut self, what: &'static str) -> Result<u16> {
        Ok(u16::from_be_bytes(self.array::<2>(what)?))
    }

    fn u32_le(&mut self, what: &'static str) -> Result<u32> {
        Ok(u32::from_le_bytes(self.array::<4>(what)?))
    }

    fn mac(&mut self, what: &'static str) -> Result<MacAddr> {
        Ok(MacAddr(self.array::<6>(what)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::airdrop::awdl::mac::BROADCAST;

    fn sample_action() -> ActionFrame {
        let self_addr = MacAddr([0x02, 0xaa, 0xbb, 0xcc, 0xdd, 0xee]);
        ActionFrame::with_tlvs(
            ActionSubtype::Psf,
            0x1234_5678,
            vec![
                Tlv::SyncParameters(SyncParameters::new(self_addr, 149)),
                Tlv::ElectionParameters(ElectionParameters {
                    flags: 0,
                    id: 0,
                    distance_to_master: 0,
                    unknown: 0,
                    top_master: self_addr,
                    top_master_metric: 60,
                    self_metric: 60,
                }),
                Tlv::ChannelSequence(ChannelSequence::default()),
                Tlv::ElectionParametersV2(ElectionParametersV2::new(self_addr, self_addr)),
                Tlv::ServiceParameters(ServiceParameters::default()),
                Tlv::DataPathState(DataPathState::new(self_addr, 0x0004)),
                Tlv::Version(VersionInfo::new(VersionInfo::DEVCLASS_MACOS)),
            ],
        )
    }

    #[test]
    fn action_frame_round_trips() {
        let frame = sample_action();
        let bytes = frame.encode();
        assert_eq!(bytes[0], VENDOR_SPECIFIC_CATEGORY);
        assert_eq!(&bytes[1..4], &AWDL_OUI);
        assert_eq!(bytes[4], AWDL_TYPE);
        assert_eq!(bytes[5], AWDL_VERSION);
        assert_eq!(bytes[6], ActionSubtype::Psf.as_u8());

        let decoded = ActionFrame::decode(&bytes).unwrap();
        assert_eq!(decoded, frame);
    }

    #[test]
    fn tlv_lengths_are_little_endian_and_exclude_the_header() {
        let frame = ActionFrame::with_tlvs(
            ActionSubtype::Psf,
            0,
            vec![Tlv::ChannelSequence(ChannelSequence::default())],
        );
        let bytes = frame.encode();
        let tlv = &bytes[16..];
        assert_eq!(tlv[0], TlvKind::ChannelSequence.as_u8());
        assert_eq!(u16::from_le_bytes([tlv[1], tlv[2]]) as usize, tlv.len() - 3);
        assert_eq!(tlv.len() % 4, 0);
    }

    #[test]
    fn sync_parameters_carry_the_channel_sequence() {
        let params = SyncParameters::new(MacAddr([1; 6]), 6);
        let decoded = SyncParameters::decode(&params.encode()).unwrap();
        assert_eq!(decoded, params);
        assert_eq!(decoded.channel_sequence.channels.len(), 16);
        assert_eq!(decoded.channel_sequence.channel_at(0).unwrap().number, 149);
        assert_eq!(decoded.channel_sequence.channel_at(8).unwrap().number, 6);
    }

    #[test]
    fn data_frame_round_trips_with_llc_header() {
        let src = MacAddr([0x02, 1, 2, 3, 4, 5]);
        let dst = MacAddr([0x02, 6, 7, 8, 9, 10]);
        let data = DataFrame::new(7, ETHERTYPE_IPV6, vec![0x60, 0, 0, 0]);
        let bytes = build_data_frame(src, dst, 1, &data);
        assert_eq!(&bytes[24..27], &[0xaa, 0xaa, 0x03]);
        assert_eq!(&bytes[27..30], &AWDL_OUI);
        assert_eq!(&bytes[30..32], &[0x08, 0x00]);
        assert_eq!(&bytes[32..34], &DATA_HEAD.to_le_bytes());

        match parse_frame(&bytes).unwrap() {
            ParsedFrame::Data {
                header,
                data: parsed,
            } => {
                assert_eq!(header.addr2, src);
                assert_eq!(parsed, data);
            }
            other => panic!("expected a data frame, got {other:?}"),
        }
    }

    #[test]
    fn action_frame_round_trips_through_80211() {
        let src = MacAddr([0x02, 1, 2, 3, 4, 5]);
        let action = sample_action();
        let bytes = build_action_frame(src, BROADCAST, 0x123, &action);
        match parse_frame(&bytes).unwrap() {
            ParsedFrame::Action {
                header,
                action: parsed,
            } => {
                assert!(header.is_action());
                assert_eq!(header.addr1, BROADCAST);
                assert_eq!(header.addr2, src);
                assert_eq!(header.addr3, AWDL_BSSID);
                assert_eq!(header.seq_ctrl >> 4, 0x123);
                assert_eq!(parsed, action);
            }
            other => panic!("expected an action frame, got {other:?}"),
        }
    }

    #[test]
    fn foreign_action_frames_are_rejected() {
        let mut bytes = sample_action().encode();
        bytes[1] = 0x00;
        bytes[2] = 0x50;
        bytes[3] = 0xf2;
        assert!(matches!(
            ActionFrame::decode(&bytes),
            Err(AirdropError::Unsupported { .. })
        ));
    }

    #[test]
    fn truncated_frames_report_what_is_missing() {
        let bytes = sample_action().encode();
        for cut in [1, 5, 10, 13, 20] {
            assert!(ActionFrame::decode(&bytes[..cut]).is_err());
        }
        let error = ActionFrame::decode(&bytes[..3]).unwrap_err();
        assert!(matches!(error, AirdropError::Truncated { .. }));
    }

    #[test]
    fn data_path_state_exposes_the_awdl_address() {
        let addr = MacAddr([0x02, 9, 8, 7, 6, 5]);
        let state = DataPathState::new(addr, 0x0001);
        let decoded = DataPathState::decode(&state.encode()).unwrap();
        assert_eq!(decoded.flags, DataPathState::DEFAULT_FLAGS);
        assert_eq!(decoded.awdl_address(), Some(addr));
    }

    #[test]
    fn arpa_tlv_appends_the_local_suffix() {
        let arpa = Arpa::new("laptop");
        let encoded = arpa.encode();
        assert_eq!(&encoded[..2], &[3, 6]);
        assert_eq!(&encoded[2..8], b"laptop");
        assert_eq!(&encoded[8..], &[0xc0, 0x0c]);
        assert_eq!(Arpa::decode(&encoded).unwrap(), arpa);
    }
}
