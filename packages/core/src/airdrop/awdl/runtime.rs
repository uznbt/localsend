//! The AWDL runtime: one event loop that owns the radio, the TUN device and
//! the election and synchronisation state.
//!
//! Everything runs on a single thread. `poll(2)` waits for packets from the
//! kernel or frames from the air, and the timeout is the next thing on the
//! schedule: an availability window boundary, a synchronisation frame, a
//! master indication frame, an election round or a peer sweep.
//!
//! The runtime does not create the monitor interface or take the card away
//! from NetworkManager; both are privileged decisions the caller makes. It
//! does configure the TUN device, including the link-local address.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::net::Ipv6Addr;
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::airdrop::awdl::data_path::{self, DataPath};
use crate::airdrop::awdl::election::{ElectionPeer, ElectionState};
use crate::airdrop::awdl::frame::{
    build_action_frame, parse_frame, ActionFrame, ActionSubtype, ChannelSequence,
    ElectionParameters, ParsedFrame, SyncParameters, Tlv, TlvKind, VersionInfo,
};
use crate::airdrop::awdl::mac::{MacAddr, BROADCAST};
use crate::airdrop::awdl::monitor::MonitorSocket;
use crate::airdrop::awdl::nl80211::Nl80211;
use crate::airdrop::awdl::radiotap;
use crate::airdrop::awdl::rtnetlink::Rtnetlink;
use crate::airdrop::awdl::schedule::{
    Schedule, ELECTION_INTERVAL_US, PEER_CLEANUP_US, PEER_TIMEOUT_US, PSF_INTERVAL_TU,
};
use crate::airdrop::awdl::sync::{SyncState, TU_US};
use crate::airdrop::awdl::tun::TunDevice;
use crate::airdrop::error::{AirdropError, Result};

/// Frames queued while the radio is on another channel.
const MAX_PENDING: usize = 256;
/// Radiotap rate for injected frames, in 500 kbit/s units: 6 Mbit/s.
const INJECTION_RATE: u8 = 12;

/// How the runtime should set up the radio.
#[derive(Debug, Clone)]
pub struct RuntimeConfig {
    /// Monitor-mode interface to transmit and receive on.
    pub monitor: String,
    /// TUN interface the kernel routes IPv6 over.
    pub tun: String,
    /// Channel to start on, and to stay on when `hop` is false.
    pub channel: u8,
    /// Follow the channel sequence, retuning every extended window.
    pub hop: bool,
    /// AWDL address; defaults to the monitor interface's address.
    pub address: Option<MacAddr>,
    /// Prefix length for the link-local address on the TUN device.
    pub prefix_len: u8,
}

impl RuntimeConfig {
    pub fn new(monitor: impl Into<String>, channel: u8) -> Self {
        Self {
            monitor: monitor.into(),
            tun: "awdl0".to_owned(),
            channel,
            hop: false,
            address: None,
            prefix_len: 64,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct RuntimeStats {
    /// Synchronisation and master indication frames sent.
    pub tx_actions: u64,
    /// Action frames received, including the card's echo of our own.
    pub rx_actions: u64,
    /// IPv6 packets wrapped and injected.
    pub tx_data: u64,
    /// Data frames received, including the card's echo of our own.
    pub rx_data: u64,
    /// Packets dropped because they had no AWDL destination or the queue was full.
    pub dropped: u64,
    /// Frames that were not radiotap, 802.11 or AWDL.
    pub malformed: u64,
    /// Peers currently in the election table.
    pub peers: usize,
}

struct Peer {
    state: ElectionPeer,
    last_seen: u64,
}

/// A running AWDL node.
pub struct Runtime {
    monitor: MonitorSocket,
    tun: TunDevice,
    radio: Nl80211,
    address: MacAddr,
    link_local: Ipv6Addr,
    sync: SyncState,
    election: ElectionState,
    data: DataPath,
    schedule: Schedule,
    peers: HashMap<MacAddr, Peer>,
    pending: VecDeque<(MacAddr, Vec<u8>)>,
    sequence: u16,
    channel: u8,
    next_psf_us: u64,
    next_mif_us: u64,
    next_election_us: u64,
    next_cleanup_us: u64,
    stats: RuntimeStats,
}

impl Runtime {
    /// Opens the monitor interface, tunes it, creates the TUN device and
    /// assigns the link-local address.
    pub fn start(config: RuntimeConfig) -> Result<Self> {
        let monitor = MonitorSocket::open(&config.monitor)?;
        monitor.set_nonblocking(true)?;

        let mut radio = Nl80211::connect()?;
        radio.set_channel(monitor.ifindex(), config.channel)?;

        let address = match config.address {
            Some(address) => address,
            None => monitor.hardware_address()?,
        };
        let link_local = address.link_local();

        let tun = TunDevice::create(&config.tun)?;
        tun.set_mtu(1500)?;
        let mut netlink = Rtnetlink::connect()?;
        netlink.disable_ipv6_address_generation(tun.ifindex()?)?;
        tun.set_up()?;
        netlink.add_ipv6_address(tun.ifindex()?, link_local.octets(), config.prefix_len)?;

        let now = now_us();
        let schedule = if config.hop {
            Schedule::hopping(ChannelSequence::default())
        } else {
            Schedule::fixed(config.channel)
        };
        tracing::info!(
            address = %address,
            link_local = %link_local,
            interface = %config.monitor,
            tun = tun.name(),
            channel = config.channel,
            hop = config.hop,
            "AWDL runtime started"
        );

        Ok(Self {
            monitor,
            tun,
            radio,
            address,
            link_local,
            sync: SyncState::new(now),
            election: ElectionState::new(address),
            data: DataPath::new(address),
            schedule,
            peers: HashMap::new(),
            pending: VecDeque::new(),
            sequence: 0,
            channel: config.channel,
            next_psf_us: now,
            next_mif_us: now,
            next_election_us: now + ELECTION_INTERVAL_US,
            next_cleanup_us: now + PEER_CLEANUP_US,
            stats: RuntimeStats::default(),
        })
    }

    pub fn address(&self) -> MacAddr {
        self.address
    }

    pub fn link_local(&self) -> Ipv6Addr {
        self.link_local
    }

    /// The interface index of the TUN device, needed to scope a link-local
    /// socket address.
    pub fn ifindex(&self) -> Result<u32> {
        self.tun.ifindex()
    }

    pub fn election(&self) -> &ElectionState {
        &self.election
    }

    pub fn stats(&self) -> RuntimeStats {
        let mut stats = self.stats.clone();
        stats.peers = self.peers.len();
        stats
    }

    /// Runs until `stop` is set, then returns the counters.
    pub fn run(mut self, stop: &AtomicBool) -> Result<RuntimeStats> {
        let mut frame_buffer = vec![0u8; 8192];
        let mut packet_buffer = vec![0u8; 65536];
        while !stop.load(Ordering::Relaxed) {
            let now = now_us();
            self.tick(now);
            self.wait(now)?;
            self.drain_monitor(&mut frame_buffer)?;
            self.drain_tun(&mut packet_buffer)?;
        }
        Ok(self.stats())
    }

    fn tick(&mut self, now: u64) {
        if self.schedule.hopping_enabled() {
            if let Some(channel) = self.schedule.retune(&self.sync, now, self.channel) {
                match self.radio.set_channel(self.monitor.ifindex(), channel) {
                    Ok(_) => {
                        self.channel = channel;
                        tracing::debug!(channel, "AWDL retuned");
                    }
                    Err(error) => tracing::warn!(%error, channel, "AWDL retune failed"),
                }
            }
        }

        if now >= self.next_psf_us {
            self.next_psf_us = now + u64::from(PSF_INTERVAL_TU) * TU_US;
            if let Err(error) = self.send_action(ActionSubtype::Psf, now) {
                tracing::warn!(%error, "AWDL synchronisation frame failed");
            }
        }

        if self.election.is_master() && now >= self.next_mif_us {
            self.next_mif_us = now + self.sync.next_aw_us(now) + self.window_us() / 2;
            if let Err(error) = self.send_action(ActionSubtype::Mif, now) {
                tracing::warn!(%error, "AWDL master indication frame failed");
            }
        }

        if now >= self.next_election_us {
            self.next_election_us = now + ELECTION_INTERVAL_US;
            self.election.tick();
            let peers = self.peer_states();
            self.election.run(&peers);
        }

        if now >= self.next_cleanup_us {
            self.next_cleanup_us = now + PEER_CLEANUP_US;
            self.peers
                .retain(|_, peer| now.saturating_sub(peer.last_seen) < PEER_TIMEOUT_US);
            let peers = self.peer_states();
            self.election.run(&peers);
        }

        self.flush(now);
    }

    fn wait(&self, now: u64) -> Result<()> {
        let mut fds = [
            libc::pollfd {
                fd: self.monitor.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: self.tun.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        let millis = self.timeout_us(now).div_ceil(1000).min(1000) as libc::c_int;
        // SAFETY: `fds` is a valid array of pollfd with its length passed.
        let status = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, millis) };
        if status < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                return Ok(());
            }
            return Err(error.into());
        }
        Ok(())
    }

    fn timeout_us(&self, now: u64) -> u64 {
        let mut next = self
            .next_psf_us
            .min(self.next_election_us)
            .min(self.next_cleanup_us);
        if self.election.is_master() {
            next = next.min(self.next_mif_us);
        }
        if self.schedule.hopping_enabled() {
            next = next.min(now + self.sync.next_aw_us(now));
        }
        next.saturating_sub(now)
    }

    fn window_us(&self) -> u64 {
        u64::from(self.sync.presence_mode.max(1)) * u64::from(self.sync.aw_period.max(1)) * TU_US
    }

    fn peer_states(&self) -> Vec<ElectionPeer> {
        self.peers.values().map(|peer| peer.state.clone()).collect()
    }

    fn send_action(&mut self, subtype: ActionSubtype, now: u64) -> Result<()> {
        let frame = self.action_frame(subtype, now);
        self.inject(&frame)?;
        self.stats.tx_actions += 1;
        Ok(())
    }

    fn action_frame(&mut self, subtype: ActionSubtype, now: u64) -> Vec<u8> {
        self.sequence = self.sequence.wrapping_add(1);
        let tlvs = action_tlvs(
            &self.election,
            &self.sync,
            &self.schedule,
            self.channel,
            now,
        );
        let action = ActionFrame::with_tlvs(subtype, now as u32, tlvs);
        build_action_frame(self.address, BROADCAST, self.sequence, &action)
    }

    fn inject(&self, frame: &[u8]) -> Result<()> {
        let mut injection = radiotap::build(INJECTION_RATE).to_vec();
        injection.extend_from_slice(frame);
        self.monitor.send(&injection)?;
        Ok(())
    }

    fn drain_monitor(&mut self, buffer: &mut [u8]) -> Result<()> {
        loop {
            let length = match self.monitor.recv(buffer) {
                Ok(0) => break,
                Ok(length) => length,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error.into()),
            };
            let payload = match radiotap::payload(&buffer[..length]) {
                Ok(payload) => payload,
                Err(_) => {
                    self.stats.malformed += 1;
                    continue;
                }
            };
            let frame = match parse_frame(payload) {
                Ok(frame) => frame,
                Err(_) => {
                    self.stats.malformed += 1;
                    continue;
                }
            };
            self.handle_frame(&frame, now_us())?;
        }
        Ok(())
    }

    fn handle_frame(&mut self, frame: &ParsedFrame, now: u64) -> Result<()> {
        match frame {
            ParsedFrame::Action { header, action } => {
                self.stats.rx_actions += 1;
                if header.addr2 != self.address {
                    self.handle_action(header.addr2, action, now);
                }
            }
            ParsedFrame::Data { header, .. } => {
                self.stats.rx_data += 1;
                if header.addr2 == self.address || !self.data.accepts(frame) {
                    return Ok(());
                }
                if let Some((_, packet)) = self.data.decapsulate(frame) {
                    if let Err(error) = self.tun.send(packet) {
                        tracing::debug!(%error, "AWDL packet not delivered to the kernel");
                    }
                }
            }
            ParsedFrame::Other(_) => {}
        }
        Ok(())
    }

    fn handle_action(&mut self, sender: MacAddr, action: &ActionFrame, now: u64) {
        let Some(Tlv::ElectionParametersV2(parameters)) = action.tlv(TlvKind::ElectionParametersV2)
        else {
            return;
        };
        let state = ElectionPeer::from_parameters(sender, parameters);
        self.peers.insert(
            sender,
            Peer {
                state,
                last_seen: now,
            },
        );

        // Only the node we follow defines the clock.
        if self.election.sync == sender {
            if let Some(Tlv::SyncParameters(parameters)) = action.tlv(TlvKind::SyncParameters) {
                if parameters.aw_period > 0 && parameters.presence_mode > 0 {
                    self.sync.aw_period = parameters.aw_period;
                    self.sync.presence_mode = parameters.presence_mode;
                    self.sync.update_from_master(
                        now,
                        parameters.tx_down_counter,
                        parameters.next_aw_seq,
                    );
                    if self.schedule.hopping_enabled() {
                        if let Some(Tlv::ChannelSequence(sequence)) =
                            action.tlv(TlvKind::ChannelSequence)
                        {
                            self.schedule.set_sequence(sequence.clone());
                        }
                    }
                }
            }
        }

        let peers = self.peer_states();
        self.election.run(&peers);
    }

    fn drain_tun(&mut self, buffer: &mut [u8]) -> Result<()> {
        loop {
            let length = match self.tun.recv(buffer) {
                Ok(0) => break,
                Ok(length) => length,
                Err(AirdropError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error),
            };
            let packet = &buffer[..length];
            let Some(peer) = data_path::destination(packet) else {
                self.stats.dropped += 1;
                continue;
            };
            let frame = self.data.encapsulate(packet, peer);
            if self.can_send(peer) {
                self.inject(&frame)?;
                self.stats.tx_data += 1;
            } else {
                if self.pending.len() >= MAX_PENDING {
                    self.pending.pop_front();
                    self.stats.dropped += 1;
                }
                self.pending.push_back((peer, frame));
            }
        }
        Ok(())
    }

    fn can_send(&self, peer: MacAddr) -> bool {
        self.can_send_at(peer, now_us())
    }

    fn can_send_at(&self, peer: MacAddr, now: u64) -> bool {
        if !self.schedule.hopping_enabled() {
            return true;
        }
        if !self.schedule.may_transmit(&self.sync, now) {
            return false;
        }
        if peer.is_multicast() {
            return self.schedule.multicast_slot(&self.sync, now);
        }
        true
    }

    fn flush(&mut self, now: u64) {
        if self.pending.is_empty() {
            return;
        }
        let mut pending = VecDeque::with_capacity(self.pending.len());
        while let Some((peer, frame)) = self.pending.pop_front() {
            if self.can_send_at(peer, now) {
                match self.inject(&frame) {
                    Ok(()) => self.stats.tx_data += 1,
                    Err(error) => tracing::warn!(%error, "AWDL data frame failed"),
                }
            } else {
                pending.push_back((peer, frame));
            }
        }
        self.pending = pending;
    }
}

/// The TLV list every synchronisation frame carries.
fn action_tlvs(
    election: &ElectionState,
    sync: &SyncState,
    schedule: &Schedule,
    channel: u8,
    now: u64,
) -> Vec<Tlv> {
    let mut parameters = SyncParameters::new(election.master, channel);
    parameters.master_channel = channel;
    parameters.next_aw_seq = sync.current_aw(now);
    parameters.tx_down_counter = sync.next_aw_tu(now);
    parameters.af_period = PSF_INTERVAL_TU;
    parameters.aw_period = sync.aw_period;
    parameters.presence_mode = sync.presence_mode;
    parameters.channel_sequence = schedule.sequence().clone();
    let window = u16::from(sync.presence_mode) * sync.aw_period;
    parameters.remaining_aw_length = parameters
        .aw_com_length
        .saturating_sub(window.saturating_sub(parameters.tx_down_counter));

    vec![
        Tlv::SyncParameters(parameters),
        Tlv::ElectionParameters(ElectionParameters {
            flags: 0,
            id: 0,
            distance_to_master: u8::try_from(election.height).unwrap_or(u8::MAX),
            unknown: 0,
            top_master: election.master,
            top_master_metric: election.master_metric,
            self_metric: election.self_metric,
        }),
        Tlv::ChannelSequence(schedule.sequence().clone()),
        Tlv::ElectionParametersV2(election.parameters()),
        Tlv::Version(VersionInfo::new(VersionInfo::DEVCLASS_MACOS)),
    ]
}

fn now_us() -> u64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: the pointer is valid for the duration of the call.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) };
    time.tv_sec as u64 * 1_000_000 + time.tv_nsec as u64 / 1000
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::airdrop::awdl::frame::{parse_frame, ParsedFrame, TlvKind};

    const SELF: MacAddr = MacAddr([0x12, 0xd4, 0x74, 0x81, 0x2d, 0xf6]);

    #[test]
    fn a_synchronisation_frame_round_trips() {
        let election = ElectionState::new(SELF);
        let sync = SyncState::new(0);
        let schedule = Schedule::fixed(149);
        let tlvs = action_tlvs(&election, &sync, &schedule, 149, 0);
        let action = ActionFrame::with_tlvs(ActionSubtype::Psf, 0, tlvs);
        let frame = build_action_frame(SELF, BROADCAST, 1, &action);
        let parsed = parse_frame(&frame).unwrap();
        let ParsedFrame::Action { action, .. } = parsed else {
            panic!("not an action frame");
        };

        assert_eq!(action.subtype, ActionSubtype::Psf);
        let Some(Tlv::SyncParameters(parameters)) = action.tlv(TlvKind::SyncParameters) else {
            panic!("no synchronisation parameters");
        };
        assert_eq!(parameters.master_addr, SELF);
        assert_eq!(parameters.next_aw_seq, 0);
        assert_eq!(parameters.tx_down_counter, 64);
        assert_eq!(parameters.master_channel, 149);
        assert_eq!(parameters.af_period, PSF_INTERVAL_TU);

        let Some(Tlv::ElectionParametersV2(parameters)) = action.tlv(TlvKind::ElectionParametersV2)
        else {
            panic!("no election parameters");
        };
        assert_eq!(parameters.master, SELF);
        assert_eq!(parameters.sync, SELF);
        assert_eq!(parameters.distance_to_master, 0);

        let Some(Tlv::ChannelSequence(sequence)) = action.tlv(TlvKind::ChannelSequence) else {
            panic!("no channel sequence");
        };
        assert!(sequence
            .channels
            .iter()
            .all(|channel| channel.number == 149));
    }

    #[test]
    fn a_late_frame_reports_the_remaining_window() {
        let election = ElectionState::new(SELF);
        let sync = SyncState::new(0);
        let schedule = Schedule::fixed(6);
        let eight_tu = 8 * TU_US;
        let tlvs = action_tlvs(&election, &sync, &schedule, 6, eight_tu);
        let Some(Tlv::SyncParameters(parameters)) = tlvs.first() else {
            panic!("no synchronisation parameters");
        };
        assert_eq!(parameters.tx_down_counter, 56);
        assert_eq!(parameters.next_aw_seq, 0);
        assert_eq!(parameters.remaining_aw_length, 8);
    }
}
