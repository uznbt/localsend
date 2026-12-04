//! AWDL synchronisation and availability windows.
//!
//! All nodes follow the master's clock. Time is divided into availability
//! windows (AWs) of 16 time units (one TU is 1024 µs); a presence mode of 4
//! groups four AWs into an extended availability window (EAW). The channel
//! sequence advances once per EAW, so the whole network is on the same channel
//! at the same time.

use crate::airdrop::awdl::frame::{Channel, ChannelSequence};

/// One 802.11 time unit in microseconds.
pub const TU_US: u64 = 1024;
/// Default availability window length, in time units.
pub const AW_PERIOD_TU: u16 = 16;
/// Default presence mode: four AWs per extended availability window.
pub const PRESENCE_MODE: u8 = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncState {
    /// Sequence number of the AW the clock was last aligned to.
    pub aw_counter: u16,
    /// Microsecond timestamp the AW counter refers to.
    pub last_update_us: u64,
    pub aw_period: u16,
    pub presence_mode: u8,
}

impl SyncState {
    pub fn new(now_us: u64) -> Self {
        Self {
            aw_counter: 0,
            last_update_us: now_us,
            aw_period: AW_PERIOD_TU,
            presence_mode: PRESENCE_MODE,
        }
    }

    fn extended_period_tu(&self) -> u64 {
        u64::from(self.presence_mode.max(1)) * u64::from(self.aw_period.max(1))
    }

    fn extended_period_us(&self) -> u64 {
        self.extended_period_tu() * TU_US
    }

    fn since_last_update(&self, now_us: u64) -> u64 {
        now_us.saturating_sub(self.last_update_us)
    }

    /// Time units until the next availability window.
    pub fn next_aw_tu(&self, now_us: u64) -> u16 {
        let period = self.extended_period_tu();
        let elapsed = self.since_last_update(now_us) / TU_US;
        (period - elapsed % period) as u16
    }

    /// Microseconds until the next availability window.
    pub fn next_aw_us(&self, now_us: u64) -> u64 {
        let period = self.extended_period_us();
        period - self.since_last_update(now_us) % period
    }

    /// Absolute AW counter at `now_us`.
    pub fn current_aw(&self, now_us: u64) -> u16 {
        let period = self.extended_period_tu();
        let elapsed = self.since_last_update(now_us) / TU_US;
        let presence = u64::from(self.presence_mode.max(1));
        let current = u64::from(self.aw_counter)
            + elapsed % period / u64::from(self.aw_period.max(1))
            + presence * (elapsed / period);
        current as u16
    }

    /// Extended AW counter at `now_us`. This is the slot used for the channel
    /// sequence.
    pub fn current_eaw(&self, now_us: u64) -> u16 {
        self.current_aw(now_us) / u16::from(self.presence_mode.max(1))
    }

    /// Signed drift, in time units, between this clock and a master that
    /// reports `time_to_next_aw` and `aw_counter`.
    pub fn error_tu(&self, now_us: u64, time_to_next_aw: u16, aw_counter: u16) -> i64 {
        let presence = i64::from(self.presence_mode.max(1));
        let eaw_period = presence * i64::from(self.aw_period.max(1));
        let current_eaw = i64::from(self.current_eaw(now_us));
        let master_eaw = i64::from(aw_counter) / presence;
        (master_eaw - current_eaw) * eaw_period
            - (i64::from(time_to_next_aw) - i64::from(self.next_aw_tu(now_us)))
    }

    /// Aligns the local clock to a master's sync parameters.
    pub fn update_from_master(&mut self, now_us: u64, time_to_next_aw: u16, aw_counter: u16) {
        let period = self.extended_period_tu();
        let elapsed = period.saturating_sub(u64::from(time_to_next_aw));
        self.last_update_us = now_us.saturating_sub(elapsed * TU_US);
        // The last two bits are not part of the master's counter.
        self.aw_counter = aw_counter & 0xfffc;
    }

    pub fn channel(&self, now_us: u64, sequence: &ChannelSequence) -> Option<Channel> {
        sequence.channel_at(self.current_eaw(now_us) as usize)
    }

    /// Whether the current EAW is reserved for multicast traffic. macOS sends
    /// multicast (including mDNS) in slots 0 and 10 only.
    pub fn is_multicast_slot(&self, now_us: u64) -> bool {
        matches!(
            self.current_eaw(now_us) % ChannelSequence::SLOTS as u16,
            0 | 10
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EAW_US: u64 = PRESENCE_MODE as u64 * AW_PERIOD_TU as u64 * TU_US;

    #[test]
    fn a_fresh_clock_starts_at_the_beginning_of_an_eaw() {
        let sync = SyncState::new(0);
        assert_eq!(sync.current_aw(0), 0);
        assert_eq!(sync.current_eaw(0), 0);
        assert_eq!(sync.next_aw_tu(0), 64);
        assert_eq!(sync.next_aw_us(0), EAW_US);
        assert!(sync.is_multicast_slot(0));
    }

    #[test]
    fn counters_advance_with_time() {
        let sync = SyncState::new(0);
        let one_aw = u64::from(AW_PERIOD_TU) * TU_US;
        assert_eq!(sync.current_aw(one_aw), 1);
        assert_eq!(sync.current_eaw(one_aw), 0);
        assert_eq!(sync.next_aw_tu(one_aw), 48);
        assert_eq!(sync.current_aw(EAW_US), 4);
        assert_eq!(sync.current_eaw(EAW_US), 1);
        assert_eq!(sync.next_aw_tu(EAW_US), 64);
    }

    #[test]
    fn the_channel_sequence_follows_the_eaw_counter() {
        let sync = SyncState::new(0);
        let sequence = ChannelSequence::default();
        assert_eq!(sync.channel(0, &sequence).unwrap().number, 149);
        assert_eq!(sync.channel(EAW_US, &sequence).unwrap().number, 149);
        let eighth = 8 * EAW_US;
        assert_eq!(sync.channel(eighth, &sequence).unwrap().number, 6);
        let sixteenth = 16 * EAW_US;
        assert_eq!(sync.channel(sixteenth, &sequence).unwrap().number, 149);
    }

    #[test]
    fn update_from_master_aligns_the_phase() {
        let mut sync = SyncState::new(0);
        // The master says the next AW starts in 32 TU, and its counter is 12.
        sync.update_from_master(1_000_000, 32, 12);
        assert_eq!(sync.aw_counter, 12);
        assert_eq!(sync.next_aw_tu(1_000_000), 32);
        // 32 TU after the EAW start is two AWs into the window.
        assert_eq!(sync.current_aw(1_000_000), 14);
    }

    #[test]
    fn error_is_zero_when_both_clocks_agree() {
        let mut sync = SyncState::new(0);
        sync.update_from_master(0, 64, 0);
        assert_eq!(sync.error_tu(0, 64, 0), 0);
    }

    #[test]
    fn error_reports_a_phase_offset() {
        let mut sync = SyncState::new(0);
        sync.update_from_master(0, 64, 0);
        // Half an AW later the master still believes it is 56 TU away, while
        // our own clock says 56 too; a master that says 48 is half an AW off.
        let half_aw = u64::from(AW_PERIOD_TU) / 2 * TU_US;
        assert_eq!(sync.error_tu(half_aw, 48, 0), 8);
    }

    #[test]
    fn multicast_slots_repeat_every_eaw() {
        let sync = SyncState::new(0);
        assert!(sync.is_multicast_slot(0));
        assert!(!sync.is_multicast_slot(EAW_US));
        assert!(sync.is_multicast_slot(10 * EAW_US));
        assert!(sync.is_multicast_slot(16 * EAW_US));
    }
}
