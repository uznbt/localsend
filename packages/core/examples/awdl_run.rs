//! Runs a complete AWDL node on a monitor interface and a TUN device.
//!
//! The interface must already be in monitor mode; taking the card away from
//! NetworkManager is left to the caller. The runtime tunes it, creates
//! `awdl0`, assigns the link-local address and then keeps the election and
//! synchronisation clock running while moving IPv6 packets between the kernel
//! and the air.
//!
//! ```text
//! sudo awdl_run --monitor wlan0 --channel 149 --duration 30
//! ping -6 -I awdl0 fe80::1234
//! ```
//!
//! Without a second node the card echoes the injected frames, so the counters
//! still show whether both directions of the link work.

#[cfg(target_os = "linux")]
fn main() {
    use localsend::airdrop::awdl::{MacAddr, Runtime, RuntimeConfig};
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    let mut config = RuntimeConfig::new("wlan0", 149);
    let mut duration = Duration::from_secs(30);

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--monitor" | "-m" => config.monitor = args.next().unwrap_or_default(),
            "--tun" | "-t" => config.tun = args.next().unwrap_or_default(),
            "--channel" | "-c" => {
                config.channel = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(149)
            }
            "--hop" => config.hop = true,
            "--address" => {
                config.address = args.next().and_then(|value| value.parse::<MacAddr>().ok())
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

    // SAFETY: the handler only stores into a static atomic.
    unsafe {
        libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
    }

    let runtime = match Runtime::start(config) {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("cannot start the AWDL runtime: {error}");
            eprintln!("the process needs CAP_NET_RAW and CAP_NET_ADMIN, /dev/net/tun,");
            eprintln!("and an interface that is already in monitor mode");
            std::process::exit(1);
        }
    };
    println!(
        "AWDL address {}, link-local {}, master {}",
        runtime.address(),
        runtime.link_local(),
        runtime.election().master
    );

    std::thread::spawn(move || {
        std::thread::sleep(duration);
        STOP.store(true, Ordering::Relaxed);
    });

    match runtime.run(&STOP) {
        Ok(stats) => {
            println!(
                "actions: {} sent, {} received; data: {} sent, {} received; \
                 {} dropped, {} malformed, {} peers",
                stats.tx_actions,
                stats.rx_actions,
                stats.tx_data,
                stats.rx_data,
                stats.dropped,
                stats.malformed,
                stats.peers
            );
        }
        Err(error) => {
            eprintln!("AWDL runtime failed: {error}");
            std::process::exit(1);
        }
    }
}

#[cfg(target_os = "linux")]
extern "C" fn on_signal(_signal: libc::c_int) {
    // The handler runs on whatever thread the kernel picks; the runtime only
    // reads the flag between poll iterations.
    STOP.store(true, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(target_os = "linux")]
static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(target_os = "linux")]
fn usage() {
    println!(
        "usage: awdl_run [--monitor wlan0] [--tun awdl0] [--channel 149] [--hop]\n\
         \x20               [--address MAC] [--duration 30]\n\n\
         The interface must already be in monitor mode. Without --hop the radio\n\
         stays on --channel; with it, the runtime follows the 16-slot channel\n\
         sequence and retunes every extended availability window."
    );
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("the AWDL runtime needs Linux monitor mode and TUN");
    std::process::exit(1);
}
