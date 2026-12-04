//! The AWDL link layer.

pub mod channels;
pub mod data_path;
pub mod election;
pub mod frame;
pub mod mac;
#[cfg(target_os = "linux")]
pub mod monitor;
#[cfg(target_os = "linux")]
pub mod nl80211;
pub mod radiotap;
pub mod sync;
#[cfg(target_os = "linux")]
pub mod tun;

pub use data_path::DataPath;
pub use election::{ElectionPeer, ElectionState};
pub use frame::{
    build_action_frame, build_data_frame, parse_frame, ActionFrame, ActionSubtype, Channel,
    ChannelSequence, DataFrame, ElectionParameters, ElectionParametersV2, ParsedFrame,
    SyncParameters, Tlv, TlvKind, VersionInfo,
};
pub use mac::MacAddr;
pub use sync::SyncState;
#[cfg(target_os = "linux")]
pub use tun::TunDevice;
