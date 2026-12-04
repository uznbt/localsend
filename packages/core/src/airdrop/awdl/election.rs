//! AWDL master election.
//!
//! Every node advertises the master it currently follows, its distance to that
//! master and two metrics. A node adopts the peer whose master has the highest
//! counter (then metric); ties are broken by the shortest path and finally by
//! the highest address, so all nodes converge on the same tree without a
//! central coordinator.

use crate::airdrop::awdl::frame::ElectionParametersV2;
use crate::airdrop::awdl::mac::MacAddr;

/// Initial metric of a node that has just started.
pub const METRIC_INIT: u32 = 60;
/// Initial election counter.
pub const COUNTER_INIT: u32 = 0;
/// The tree is not allowed to grow deeper than this.
pub const TREE_MAX_HEIGHT: u32 = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElectionState {
    pub self_addr: MacAddr,
    pub master: MacAddr,
    pub sync: MacAddr,
    pub height: u32,
    pub master_metric: u32,
    pub self_metric: u32,
    pub master_counter: u32,
    pub self_counter: u32,
}

impl ElectionState {
    pub fn new(self_addr: MacAddr) -> Self {
        Self {
            self_addr,
            master: self_addr,
            sync: self_addr,
            height: 0,
            master_metric: METRIC_INIT,
            self_metric: METRIC_INIT,
            master_counter: COUNTER_INIT,
            self_counter: COUNTER_INIT,
        }
    }

    pub fn is_master(&self) -> bool {
        self.master == self.self_addr
    }

    /// Runs one election round over the peers heard during the last interval.
    ///
    /// Invalid peers (too old, wrong version) must be filtered by the caller;
    /// `valid` is still honoured for convenience.
    pub fn run(&mut self, peers: &[ElectionPeer]) {
        let previous_master = self.master;
        let previous_sync = self.sync;

        self.height = 0;
        self.master = self.self_addr;
        self.sync = self.self_addr;
        self.master_metric = self.self_metric;
        self.master_counter = self.self_counter;

        let mut best = self.clone();
        for peer in peers.iter().filter(|peer| peer.valid) {
            if peer.height + 1 > TREE_MAX_HEIGHT {
                continue;
            }
            if peer.sync == self.self_addr {
                // Following this peer would create a cycle.
                continue;
            }
            let comparison = compare_master(peer, &best);
            if comparison < 0 {
                continue;
            }
            if comparison == 0 {
                if peer.height > best.height {
                    continue;
                }
                if peer.height == best.height && peer.addr <= best.self_addr {
                    continue;
                }
            }
            best = ElectionPeer {
                addr: peer.addr,
                height: peer.height,
                master: peer.master,
                sync: peer.sync,
                master_metric: peer.master_metric,
                self_metric: peer.self_metric,
                master_counter: peer.master_counter,
                self_counter: peer.self_counter,
                valid: true,
                supports_v2: peer.supports_v2,
            }
            .into_state();
        }

        if best.self_addr != self.self_addr {
            self.master = best.master;
            self.sync = best.self_addr;
            self.master_metric = best.master_metric;
            self.master_counter = best.master_counter;
            self.height = best.height + 1;
        }

        if self.master != previous_master || self.sync != previous_sync {
            tracing::debug!(
                self_addr = %self.self_addr,
                master = %self.master,
                sync = %self.sync,
                height = self.height,
                "AWDL election tree changed"
            );
        }
    }

    /// Advances the election counter. The master increments it periodically so
    /// that a newer master wins over a stale one.
    pub fn tick(&mut self) {
        if self.is_master() {
            self.self_counter = self.self_counter.wrapping_add(1);
            self.master_counter = self.self_counter;
        }
    }

    pub fn parameters(&self) -> ElectionParametersV2 {
        ElectionParametersV2 {
            master: self.master,
            sync: self.sync,
            master_counter: self.master_counter,
            distance_to_master: self.height,
            master_metric: self.master_metric,
            self_metric: self.self_metric,
            unknown: 0,
            reserved: 0,
            self_counter: self.self_counter,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElectionPeer {
    pub addr: MacAddr,
    pub height: u32,
    pub master: MacAddr,
    pub sync: MacAddr,
    pub master_metric: u32,
    pub self_metric: u32,
    pub master_counter: u32,
    pub self_counter: u32,
    pub valid: bool,
    pub supports_v2: bool,
}

impl ElectionPeer {
    pub fn from_parameters(addr: MacAddr, params: &ElectionParametersV2) -> Self {
        Self {
            addr,
            height: params.distance_to_master,
            master: params.master,
            sync: params.sync,
            master_metric: params.master_metric,
            self_metric: params.self_metric,
            master_counter: params.master_counter,
            self_counter: params.self_counter,
            valid: true,
            supports_v2: true,
        }
    }

    fn into_state(self) -> ElectionState {
        ElectionState {
            self_addr: self.addr,
            master: self.master,
            sync: self.sync,
            height: self.height,
            master_metric: self.master_metric,
            self_metric: self.self_metric,
            master_counter: self.master_counter,
            self_counter: self.self_counter,
        }
    }
}

fn compare_master(peer: &ElectionPeer, best: &ElectionState) -> i32 {
    let counter = peer.master_counter.cmp(&best.master_counter);
    let ordering = match counter {
        std::cmp::Ordering::Equal => peer.master_metric.cmp(&best.master_metric),
        other => other,
    };
    match ordering {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(last: u8) -> MacAddr {
        MacAddr([0x02, 0, 0, 0, 0, last])
    }

    fn peer(node: u8, master: u8, height: u32, counter: u32, metric: u32) -> ElectionPeer {
        ElectionPeer {
            addr: addr(node),
            height,
            master: addr(master),
            sync: addr(master),
            master_metric: metric,
            self_metric: metric,
            master_counter: counter,
            self_counter: counter,
            valid: true,
            supports_v2: true,
        }
    }

    #[test]
    fn a_lone_node_is_its_own_master() {
        let state = ElectionState::new(addr(1));
        assert!(state.is_master());
        assert_eq!(state.master, addr(1));
        assert_eq!(state.height, 0);
    }

    #[test]
    fn a_master_with_a_higher_counter_wins() {
        let mut state = ElectionState::new(addr(1));
        state.run(&[peer(2, 2, 0, 5, 60)]);
        assert_eq!(state.master, addr(2));
        assert_eq!(state.sync, addr(2));
        assert_eq!(state.height, 1);
        assert!(!state.is_master());
    }

    #[test]
    fn a_lower_counter_is_ignored() {
        let mut state = ElectionState::new(addr(1));
        state.self_counter = 9;
        state.master_counter = 9;
        state.run(&[peer(2, 2, 0, 5, 60)]);
        assert!(state.is_master());
    }

    #[test]
    fn equal_counters_compare_metrics() {
        let mut state = ElectionState::new(addr(1));
        state.self_metric = 10;
        state.master_metric = 10;
        state.run(&[peer(2, 2, 0, 0, 60)]);
        assert_eq!(state.master, addr(2));
    }

    #[test]
    fn a_shorter_path_wins_a_metric_tie() {
        let mut state = ElectionState::new(addr(1));
        state.run(&[peer(2, 7, 3, 4, 60), peer(3, 7, 1, 4, 60)]);
        assert_eq!(state.master, addr(7));
        assert_eq!(state.sync, addr(3));
        assert_eq!(state.height, 2);
    }

    #[test]
    fn the_highest_address_breaks_a_full_tie() {
        let mut state = ElectionState::new(addr(1));
        state.run(&[peer(2, 7, 1, 4, 60), peer(3, 7, 1, 4, 60)]);
        assert_eq!(state.sync, addr(3));
    }

    #[test]
    fn a_cycle_is_not_followed() {
        let mut state = ElectionState::new(addr(1));
        let mut cyclic = peer(2, 2, 0, 5, 60);
        cyclic.sync = addr(1);
        state.run(&[cyclic]);
        assert!(state.is_master());
    }

    #[test]
    fn a_tree_that_is_too_deep_is_ignored() {
        let mut state = ElectionState::new(addr(1));
        state.run(&[peer(2, 2, TREE_MAX_HEIGHT, 5, 60)]);
        assert!(state.is_master());
    }

    #[test]
    fn the_master_counter_moves_only_on_the_master() {
        let mut state = ElectionState::new(addr(1));
        state.tick();
        assert_eq!(state.self_counter, 1);
        assert_eq!(state.master_counter, 1);

        state.run(&[peer(2, 2, 0, 5, 60)]);
        state.tick();
        assert_eq!(state.self_counter, 1);
        assert_eq!(state.master_counter, 5);
    }

    #[test]
    fn parameters_round_trip_through_the_wire_type() {
        let mut state = ElectionState::new(addr(1));
        state.run(&[peer(2, 3, 1, 2, 50)]);
        let params = state.parameters();
        assert_eq!(params.master, addr(3));
        assert_eq!(params.sync, addr(2));
        assert_eq!(params.distance_to_master, 2);
        assert_eq!(params.master_metric, 50);
    }
}
