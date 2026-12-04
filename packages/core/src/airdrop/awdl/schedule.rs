//! Channel hopping and transmit timing.
//!
//! The whole network shares one clock, so the channel is a pure function of
//! the extended availability window counter: slot `n % 16` of the channel
//! sequence. Nodes retune at the start of an availability window, and no frame
//! may start within [`GUARD_TU`] of a window boundary, where the radio is
//! changing channel.

use crate::airdrop::awdl::frame::{Channel, ChannelSequence};
use crate::airdrop::awdl::sync::SyncState;

/// Guard interval at both ends of an availability window, in time units.
pub const GUARD_TU: u16 = 5;
/// Distance between two synchronisation frames, in time units.
pub const PSF_INTERVAL_TU: u16 = 110;
/// How often the election counter advances, in microseconds (OWL's "PI").
pub const ELECTION_INTERVAL_US: u64 = 3_140_000;
/// A peer that has not been heard for this long is dropped.
pub const PEER_TIMEOUT_US: u64 = 60_000_000;
/// How often expired peers are swept.
pub const PEER_CLEANUP_US: u64 = 5_000_000;

/// The channel sequence a node follows and whether it actually retunes.
pub struct Schedule {
    sequence: ChannelSequence,
    hopping: bool,
}

impl Schedule {
    /// Follows a channel sequence, retuning at every extended window.
    pub fn hopping(sequence: ChannelSequence) -> Self {
        Self {
            sequence,
            hopping: true,
        }
    }

    /// Stays on one channel, advertising it in every slot.
    pub fn fixed(channel: u8) -> Self {
        let channel = Channel::opclass(channel, opclass(channel));
        let sequence = ChannelSequence {
            channels: vec![channel; ChannelSequence::SLOTS],
            ..ChannelSequence::default()
        };
        Self {
            sequence,
            hopping: false,
        }
    }

    pub fn sequence(&self) -> &ChannelSequence {
        &self.sequence
    }

    pub fn set_sequence(&mut self, sequence: ChannelSequence) {
        self.sequence = sequence;
    }

    pub fn hopping_enabled(&self) -> bool {
        self.hopping
    }

    /// Channel sequence slot at `now_us`.
    pub fn slot(&self, sync: &SyncState, now_us: u64) -> usize {
        usize::from(sync.current_eaw(now_us)) % ChannelSequence::SLOTS
    }

    pub fn channel(&self, sync: &SyncState, now_us: u64) -> Option<Channel> {
        self.sequence.channel_at(self.slot(sync, now_us))
    }

    pub fn channel_number(&self, sync: &SyncState, now_us: u64) -> Option<u8> {
        self.channel(sync, now_us).map(|channel| channel.number)
    }

    /// The channel to switch to, if the radio is on the wrong one.
    pub fn retune(&self, sync: &SyncState, now_us: u64, current: u8) -> Option<u8> {
        if !self.hopping {
            return None;
        }
        let channel = self.channel_number(sync, now_us)?;
        (channel != current).then_some(channel)
    }

    /// Multicast (mDNS, neighbour discovery) only goes out in slots 0 and 10.
    pub fn multicast_slot(&self, sync: &SyncState, now_us: u64) -> bool {
        matches!(self.slot(sync, now_us), 0 | 10)
    }

    /// Whether a frame may start now, without running into a retune.
    pub fn may_transmit(&self, sync: &SyncState, now_us: u64) -> bool {
        if !self.hopping {
            return true;
        }
        let next = u64::from(sync.next_aw_tu(now_us));
        let window = u64::from(sync.presence_mode.max(1)) * u64::from(sync.aw_period.max(1));
        next >= u64::from(GUARD_TU) && window.saturating_sub(next) >= u64::from(GUARD_TU)
    }
}

/// The global operating class of a channel: 2.4 GHz or 5 GHz.
pub fn opclass(channel: u8) -> u8 {
    if channel >= 36 {
        0x80
    } else {
        0x51
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::airdrop::awdl::sync::{AW_PERIOD_TU, PRESENCE_MODE, TU_US};

    const EAW_US: u64 = PRESENCE_MODE as u64 * AW_PERIOD_TU as u64 * TU_US;

    fn hopping() -> Schedule {
        Schedule::hopping(ChannelSequence::default())
    }

    #[test]
    fn the_default_sequence_alternates_149_and_6() {
        let schedule = hopping();
        let sync = SyncState::new(0);
        assert_eq!(schedule.channel_number(&sync, 0), Some(149));
        assert_eq!(schedule.channel_number(&sync, 7 * EAW_US), Some(149));
        assert_eq!(schedule.channel_number(&sync, 8 * EAW_US), Some(6));
        assert_eq!(schedule.channel_number(&sync, 15 * EAW_US), Some(6));
        assert_eq!(schedule.channel_number(&sync, 16 * EAW_US), Some(149));
    }

    #[test]
    fn a_fixed_schedule_never_retunes() {
        let schedule = Schedule::fixed(44);
        let sync = SyncState::new(0);
        assert_eq!(schedule.channel_number(&sync, 8 * EAW_US), Some(44));
        assert_eq!(schedule.retune(&sync, 8 * EAW_US, 44), None);
        assert!(schedule.may_transmit(&sync, EAW_US - 1));
    }

    #[test]
    fn hopping_retunes_at_the_window_boundary() {
        let schedule = hopping();
        let sync = SyncState::new(0);
        assert_eq!(schedule.retune(&sync, 0, 149), None);
        assert_eq!(schedule.retune(&sync, 8 * EAW_US, 149), Some(6));
        assert_eq!(schedule.retune(&sync, 8 * EAW_US, 6), None);
    }

    #[test]
    fn the_guard_blocks_both_ends_of_a_window() {
        let schedule = hopping();
        let sync = SyncState::new(0);
        let one_tu = TU_US;
        assert!(schedule.may_transmit(&sync, 6 * one_tu));
        assert!(!schedule.may_transmit(&sync, 0));
        assert!(!schedule.may_transmit(&sync, 3 * one_tu));
        assert!(!schedule.may_transmit(&sync, EAW_US - 2 * one_tu));
    }

    #[test]
    fn only_slots_zero_and_ten_carry_multicast() {
        let schedule = hopping();
        let sync = SyncState::new(0);
        assert!(schedule.multicast_slot(&sync, 0));
        assert!(!schedule.multicast_slot(&sync, EAW_US));
        assert!(schedule.multicast_slot(&sync, 10 * EAW_US));
        assert!(schedule.multicast_slot(&sync, 16 * EAW_US));
    }

    #[test]
    fn operating_classes_follow_the_band() {
        assert_eq!(opclass(6), 0x51);
        assert_eq!(opclass(44), 0x80);
        assert_eq!(opclass(149), 0x80);
    }
}
