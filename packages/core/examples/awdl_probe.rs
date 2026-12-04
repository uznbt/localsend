//! Checks that a monitor interface can carry AWDL frames end to end.
//!
//! The probe sends two kinds of frames: a plain probe request (the control,
//! which any card that injects can transmit) and a periodic synchronisation
//! frame with the same TLVs macOS sends. It then reads the interface back and
//! decodes its own frames, which validates the radiotap header, the 802.11
//! header, the AWDL body and every TLV on real hardware without an iPhone.
//!
//! Create the monitor interface first, for example:
//!
//! ```text
//! sudo iw phy phy0 interface add mon0 type monitor
//! sudo ip link set mon0 up
//! cargo run -p localsend --features airdrop --example awdl_probe -- --interface mon0 --channel 6
//! ```

#[cfg(target_os = "linux")]
fn main() {
    use localsend::airdrop::awdl::monitor::MonitorSocket;
    use localsend::airdrop::awdl::radiotap;
    use localsend::airdrop::awdl::{parse_frame, MacAddr, ParsedFrame};
    use std::time::{Duration, Instant};

    let mut interface = "mon0".to_owned();
    let mut channel: Option<u8> = None;
    let mut duration = Duration::from_secs(5);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--interface" | "-i" => {
                interface = args.next().unwrap_or_default();
            }
            "--channel" | "-c" => {
                channel = args.next().and_then(|value| value.parse().ok());
            }
            "--duration" | "-d" => {
                duration = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .map(Duration::from_secs)
                    .unwrap_or(duration);
            }
            "-h" | "--help" => {
                usage();
                return;
            }
            other => {
                eprintln!("unknown argument: {other}");
                usage();
                std::process::exit(2);
            }
        }
    }

    if let Some(channel) = channel {
        println!("setting {interface} to channel {channel}");
        if let Err(error) = tune(&interface, channel) {
            eprintln!("cannot set channel {channel}: {error}; continuing anyway");
        }
    }

    let socket = match MonitorSocket::open(&interface) {
        Ok(socket) => socket,
        Err(error) => {
            eprintln!("cannot open {interface}: {error}");
            eprintln!("create it with: sudo iw phy phy0 interface add {interface} type monitor");
            std::process::exit(1);
        }
    };
    println!(
        "injecting on {} (ifindex {})",
        socket.interface(),
        socket.ifindex()
    );

    // A monitor interface only accepts frames whose source address is its own
    // on some cards, so the probe uses the interface address. A real AWDL
    // stack sets the interface address to its random AWDL address instead.
    let interface_addr = interface_address(&interface);
    let self_addr = interface_addr.unwrap_or_else(MacAddr::random_local);
    println!(
        "source address {self_addr}{}",
        if interface_addr.is_some() {
            ""
        } else {
            " (random; cannot read the interface address)"
        }
    );

    let channel = channel.unwrap_or(6);
    let probe = probe_request(self_addr, channel);
    let awdl = awdl_frame(self_addr);

    println!(
        "sending a probe request and a {} byte PSF frame",
        awdl.len()
    );
    for _ in 0..5 {
        send(&socket, 2, &probe);
    }
    for _ in 0..10 {
        send(&socket, 2, &awdl);
    }

    if let Err(error) = socket.set_nonblocking(true) {
        eprintln!("cannot make the socket non-blocking: {error}");
        std::process::exit(1);
    }

    let deadline = Instant::now() + duration;
    let mut buffer = vec![0u8; 8192];
    let mut stats = Stats::default();

    while Instant::now() < deadline {
        let length = match socket.recv(&mut buffer) {
            Ok(0) => break,
            Ok(length) => length,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            Err(error) => {
                eprintln!("receive failed: {error}");
                break;
            }
        };
        let frame = &buffer[..length];
        if radiotap::flags(frame).is_some_and(|flags| flags & radiotap::FLAG_BAD_FCS != 0) {
            stats.bad_fcs += 1;
            continue;
        }
        let payload = match radiotap::payload(frame) {
            Ok(payload) => payload,
            Err(_) => continue,
        };
        match parse_frame(payload) {
            Ok(ParsedFrame::Action { header, action }) => {
                if header.addr2 == self_addr {
                    stats.own_action += 1;
                    if stats.own_action == 1 {
                        println!("own AWDL frame echoed, decoded {} TLVs:", action.tlvs.len());
                        for tlv in &action.tlvs {
                            println!("  {:?}", tlv.kind());
                        }
                    }
                } else {
                    stats.peer_action += 1;
                    println!("peer {} sent a PSF frame", header.addr2);
                }
            }
            Ok(parsed) => {
                let header = parsed.header();
                if header.addr2 == self_addr {
                    if header.frame_control & 0x00f0 == 0x0040 {
                        stats.own_probe += 1;
                    } else {
                        stats.own_other += 1;
                    }
                } else {
                    stats.other += 1;
                }
            }
            Err(error) => {
                stats.other += 1;
                tracing::debug!(%error, "undecodable frame");
            }
        }
    }

    println!(
        "own probe requests: {}, own AWDL frames: {}, own other: {}",
        stats.own_probe, stats.own_action, stats.own_other
    );
    println!(
        "peer AWDL frames: {}, other frames: {}, bad FCS: {}",
        stats.peer_action, stats.other, stats.bad_fcs
    );

    if stats.own_action > 0 {
        println!("RESULT: injection and AWDL decoding work");
    } else if stats.own_probe > 0 {
        eprintln!("RESULT: the card injects, but dropped the AWDL frame; check the source address");
        std::process::exit(1);
    } else {
        eprintln!("RESULT: no own frame came back; injection or monitor mode is not working");
        std::process::exit(1);
    }
}

#[cfg(target_os = "linux")]
fn interface_address(interface: &str) -> Option<localsend::airdrop::awdl::MacAddr> {
    std::fs::read_to_string(format!("/sys/class/net/{interface}/address"))
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// Retunes the interface through nl80211 and reads the frequency back.
#[cfg(target_os = "linux")]
fn tune(interface: &str, channel: u8) -> Result<(), String> {
    use localsend::airdrop::awdl::nl80211::Nl80211;

    let ifindex: u32 = std::fs::read_to_string(format!("/sys/class/net/{interface}/ifindex"))
        .map_err(|error| format!("cannot read the ifindex: {error}"))?
        .trim()
        .parse()
        .map_err(|error| format!("cannot parse the ifindex: {error}"))?;

    let mut nl80211 = Nl80211::connect().map_err(|error| error.to_string())?;
    let frequency = nl80211
        .set_channel(ifindex, channel)
        .map_err(|error| error.to_string())?;
    match nl80211.interface_frequency(ifindex) {
        Ok(Some(actual)) if actual == frequency => println!("tuned to {actual} MHz"),
        Ok(Some(actual)) => println!("requested {frequency} MHz, interface reports {actual} MHz"),
        Ok(None) => println!("tuned to {frequency} MHz (interface reports no frequency)"),
        Err(error) => println!("tuned to {frequency} MHz (read-back failed: {error})"),
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn send(socket: &localsend::airdrop::awdl::monitor::MonitorSocket, rate_500kbps: u8, frame: &[u8]) {
    let mut radiotap_header = localsend::airdrop::awdl::radiotap::build(rate_500kbps).to_vec();
    radiotap_header.extend_from_slice(frame);
    if let Err(error) = socket.send(&radiotap_header) {
        eprintln!("send failed: {error}");
        std::process::exit(1);
    }
    std::thread::sleep(std::time::Duration::from_millis(20));
}

#[cfg(target_os = "linux")]
fn probe_request(src: localsend::airdrop::awdl::MacAddr, channel: u8) -> Vec<u8> {
    use localsend::airdrop::awdl::frame::Ieee80211Header;
    use localsend::airdrop::awdl::mac::BROADCAST;

    let header = Ieee80211Header {
        frame_control: 0x0040, // management, probe request
        duration: 0,
        addr1: BROADCAST,
        addr2: src,
        addr3: BROADCAST,
        seq_ctrl: 0,
    };
    let mut frame = header.encode().to_vec();
    frame.extend_from_slice(&[0x00, 0x00]); // wildcard SSID
    frame.extend_from_slice(&[0x01, 0x04, 0x82, 0x84, 0x8b, 0x96]); // rates
    frame.extend_from_slice(&[0x03, 0x01, channel]); // DS parameter set
    frame
}

#[cfg(target_os = "linux")]
fn awdl_frame(self_addr: localsend::airdrop::awdl::MacAddr) -> Vec<u8> {
    use localsend::airdrop::awdl::frame::{
        ActionFrame, ActionSubtype, ChannelSequence, DataPathState, ElectionParameters,
        ElectionParametersV2, ServiceParameters, SyncParameters, Tlv, VersionInfo,
    };
    use localsend::airdrop::awdl::mac::BROADCAST;
    use std::time::{SystemTime, UNIX_EPOCH};

    let now_us = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_micros() as u32)
        .unwrap_or_default();

    let mut sync = SyncParameters::new(self_addr, 149);
    sync.channel_sequence = ChannelSequence::default();
    let action = ActionFrame::with_tlvs(
        ActionSubtype::Psf,
        now_us,
        vec![
            Tlv::SyncParameters(sync),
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
    );
    localsend::airdrop::awdl::build_action_frame(self_addr, BROADCAST, 0, &action)
}

#[cfg(target_os = "linux")]
#[derive(Default)]
struct Stats {
    own_probe: usize,
    own_action: usize,
    own_other: usize,
    peer_action: usize,
    other: usize,
    bad_fcs: usize,
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("the AWDL probe needs Linux monitor mode");
    std::process::exit(1);
}

#[cfg(target_os = "linux")]
fn usage() {
    println!(
        "usage: awdl_probe [--interface mon0] [--channel 6] [--duration 5]\n\n\
         The interface must already exist in monitor mode:\n  \
         sudo iw phy phy0 interface add mon0 type monitor\n  sudo ip link set mon0 up"
    );
}
