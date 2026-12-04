//! The AWDL link layer.

pub mod election;
pub mod frame;
pub mod mac;
#[cfg(target_os = "linux")]
pub mod monitor;
pub mod radiotap;
pub mod sync;

pub use election::{ElectionPeer, ElectionState};
pub use frame::{
    build_action_frame, build_data_frame, parse_frame, ActionFrame, ActionSubtype, Channel,
    ChannelSequence, DataFrame, ElectionParameters, ElectionParametersV2, ParsedFrame,
    SyncParameters, Tlv, TlvKind, VersionInfo,
};
pub use mac::MacAddr;
pub use sync::SyncState;
