//! Runs the AWDL data path on a real TUN device.
//!
//! Creates `awdl0`, brings it up, assigns the link-local address derived from
//! the AWDL address, then moves packets between the kernel and a monitor
//! interface: everything the kernel sends is wrapped in an AWDL data frame and
//! injected, and every AWDL data frame received is unwrapped and counted.
//!
//! ```text
//! sudo awdl_tun --interface awdl0 --monitor wlan0 --peer <own mac> --channel 149
//! # in another shell:
//! ping -6 -I awdl0 fe80::1234
//! ```
//!
//! Pointing `--peer` at the monitor interface's own address makes the card
//! echo the injected frames, which exercises the whole path without a peer.

#[cfg(target_os = "linux")]
fn main() {
    use localsend::airdrop::awdl::monitor::MonitorSocket;
    use localsend::airdrop::awdl::radiotap;
    use localsend::airdrop::awdl::{parse_frame, DataPath, MacAddr, TunDevice};
    use std::process::Command;
    use std::time::{Duration, Instant};

    let mut interface = "awdl0".to_owned();
    let mut monitor_interface: Option<String> = None;
    let mut peer: Option<MacAddr> = None;
    let mut local: Option<MacAddr> = None;
    let mut channel: Option<u8> = None;
    let mut mtu: u32 = 1500;
    let mut duration = Duration::from_secs(6);

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--interface" | "-i" => interface = args.next().unwrap_or_default(),
            "--monitor" | "-m" => monitor_interface = args.next(),
            "--peer" => peer = args.next().and_then(|value| value.parse().ok()),
            "--local" => local = args.next().and_then(|value| value.parse().ok()),
            "--channel" | "-c" => channel = args.next().and_then(|value| value.parse().ok()),
            "--mtu" => {
                mtu = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(mtu);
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

    let monitor_addr = monitor_interface.as_deref().and_then(interface_address);
    let local = local.or(monitor_addr).unwrap_or_else(MacAddr::random_local);
    let peer = peer.unwrap_or(local);
    let link_local = local.link_local();

    let tun = match TunDevice::create(&interface) {
        Ok(tun) => tun,
        Err(error) => {
            eprintln!("cannot create {interface}: {error}");
            eprintln!("the process needs CAP_NET_ADMIN and /dev/net/tun");
            std::process::exit(1);
        }
    };
    if let Err(error) = tun.set_mtu(mtu) {
        eprintln!("cannot set the MTU: {error}");
    }
    if let Err(error) = tun.set_up() {
        eprintln!("cannot bring {} up: {error}", tun.name());
    }
    let status = Command::new("ip")
        .args([
            "-6",
            "addr",
            "add",
            &format!("{link_local}/64"),
            "dev",
            tun.name(),
            "nodad",
        ])
        .status();
    match status {
        Ok(status) if status.success() => {}
        Ok(_) => eprintln!("{link_local} may already be assigned"),
        Err(error) => eprintln!("cannot run ip: {error}"),
    }
    println!(
        "{} up, {link_local} on it, AWDL address {local}, peer {peer}",
        tun.name()
    );

    let monitor = match &monitor_interface {
        Some(interface) => match MonitorSocket::open(interface) {
            Ok(socket) => {
                if let Some(channel) = channel {
                    if let Err(error) = tune(interface, channel) {
                        eprintln!("cannot tune {interface} to {channel}: {error}");
                    }
                }
                if let Err(error) = socket.set_nonblocking(true) {
                    eprintln!("cannot make the monitor socket non-blocking: {error}");
                }
                Some(socket)
            }
            Err(error) => {
                eprintln!("cannot open {interface}: {error}");
                std::process::exit(1);
            }
        },
        None => None,
    };

    let mut path = DataPath::new(local);
    let mut packet_buffer = vec![0u8; 65536];
    let mut frame_buffer = vec![0u8; 8192];
    let mut stats = Stats::default();
    let deadline = Instant::now() + duration;

    while Instant::now() < deadline {
        match tun.recv(&mut packet_buffer) {
            Ok(length) => {
                let packet = &packet_buffer[..length];
                stats.from_kernel += 1;
                if let Some((source, destination)) = ipv6_addresses(packet) {
                    println!("kernel {source} -> {destination} ({} bytes)", packet.len());
                } else {
                    println!("kernel sent {} bytes that are not IPv6", packet.len());
                }
                if let Some(monitor) = &monitor {
                    let frame = path.encapsulate(packet, peer);
                    let mut injection = radiotap::build(12).to_vec();
                    injection.extend_from_slice(&frame);
                    match monitor.send(&injection) {
                        Ok(()) => stats.sent += 1,
                        Err(error) => eprintln!("injection failed: {error}"),
                    }
                }
            }
            Err(error) if is_would_block(&error) => {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(error) => {
                eprintln!("TUN read failed: {error}");
                break;
            }
        }

        let Some(monitor) = &monitor else {
            continue;
        };
        loop {
            match monitor.recv(&mut frame_buffer) {
                Ok(0) => break,
                Ok(length) => {
                    let payload = match radiotap::payload(&frame_buffer[..length]) {
                        Ok(payload) => payload,
                        Err(_) => continue,
                    };
                    let Ok(parsed) = parse_frame(payload) else {
                        continue;
                    };
                    if let Some((sender, packet)) = path.decapsulate(&parsed) {
                        stats.echoed += 1;
                        println!("awdl {sender} -> us ({} bytes)", packet.len());
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(error) => {
                    eprintln!("monitor read failed: {error}");
                    break;
                }
            }
        }
    }

    println!(
        "kernel packets: {}, AWDL frames sent: {}, AWDL frames received: {}",
        stats.from_kernel, stats.sent, stats.echoed
    );
    if stats.from_kernel == 0 {
        eprintln!("no packet left the kernel; is the interface up with an IPv6 address?");
        std::process::exit(1);
    }
    if monitor.is_some() && stats.sent > 0 && stats.echoed == 0 {
        eprintln!("nothing came back from the monitor interface");
        std::process::exit(1);
    }
}

#[cfg(target_os = "linux")]
fn is_would_block(error: &localsend::airdrop::error::AirdropError) -> bool {
    matches!(
        error,
        localsend::airdrop::error::AirdropError::Io(error)
            if error.kind() == std::io::ErrorKind::WouldBlock
    )
}

#[cfg(target_os = "linux")]
fn interface_address(interface: &str) -> Option<localsend::airdrop::awdl::MacAddr> {
    std::fs::read_to_string(format!("/sys/class/net/{interface}/address"))
        .ok()?
        .trim()
        .parse()
        .ok()
}

#[cfg(target_os = "linux")]
fn tune(interface: &str, channel: u8) -> Result<(), String> {
    use localsend::airdrop::awdl::nl80211::Nl80211;

    let ifindex: u32 = std::fs::read_to_string(format!("/sys/class/net/{interface}/ifindex"))
        .map_err(|error| format!("cannot read the ifindex: {error}"))?
        .trim()
        .parse()
        .map_err(|error| format!("cannot parse the ifindex: {error}"))?;
    let mut nl80211 = Nl80211::connect().map_err(|error| error.to_string())?;
    nl80211
        .set_channel(ifindex, channel)
        .map_err(|error| error.to_string())?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn ipv6_addresses(packet: &[u8]) -> Option<(std::net::Ipv6Addr, std::net::Ipv6Addr)> {
    if packet.len() < 40 || packet[0] >> 4 != 6 {
        return None;
    }
    let source = std::net::Ipv6Addr::from(<[u8; 16]>::try_from(&packet[8..24]).ok()?);
    let destination = std::net::Ipv6Addr::from(<[u8; 16]>::try_from(&packet[24..40]).ok()?);
    Some((source, destination))
}

#[cfg(target_os = "linux")]
#[derive(Default)]
struct Stats {
    from_kernel: usize,
    sent: usize,
    echoed: usize,
}

#[cfg(target_os = "linux")]
fn usage() {
    println!(
        "usage: awdl_tun [--interface awdl0] [--monitor wlan0] [--peer MAC]\n\
         \x20              [--local MAC] [--channel 149] [--mtu 1500] [--duration 6]\n\n\
         Creates the TUN device, brings it up and assigns the EUI-64 link-local\n\
         address. With --monitor it also injects every packet as an AWDL data frame."
    );
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("the AWDL data path needs Linux TUN and monitor mode");
    std::process::exit(1);
}
