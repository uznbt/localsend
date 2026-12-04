//! Runs a complete AirDrop node: AWDL radio, HTTPS receiver and mDNS.
//!
//! The interface must already be in monitor mode; taking the card away from
//! NetworkManager is left to the caller, exactly like `awdl_run`. The node
//! creates `awdl0`, assigns its link-local address, binds the AirDrop receiver
//! to it and advertises `_airdrop._tcp` on that interface.
//!
//! ```text
//! sudo airdrop_run --monitor wlan0 --channel 149 --destination ~/Downloads
//! ```
//!
//! `--send-self` exercises the whole stack on a single machine: the card
//! echoes the injected frames, so the node can reach its own link-local
//! address over the radio. That covers mDNS-free discovery, TLS, `/Ask`,
//! `/Upload`, DVZip and CPIO in one run without an Apple device.

#[cfg(target_os = "linux")]
fn main() {
    use localsend::airdrop::awdl::RuntimeConfig;
    use localsend::airdrop::client::Client;
    use localsend::airdrop::service::{Node, NodeConfig};
    use localsend::airdrop::tls::Identity;
    use std::path::PathBuf;
    use std::time::Duration;

    let mut runtime = RuntimeConfig::new("wlan0", 149);
    let mut destination = std::env::temp_dir().join("airdrop");
    let mut name = "Linux".to_string();
    let mut duration = Duration::from_secs(60);
    let mut advertise = true;
    let mut send_self = false;
    let mut files: Vec<PathBuf> = Vec::new();

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--monitor" | "-m" => runtime.monitor = args.next().unwrap_or_default(),
            "--tun" | "-t" => runtime.tun = args.next().unwrap_or_default(),
            "--channel" | "-c" => {
                runtime.channel = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(149)
            }
            "--hop" => runtime.hop = true,
            "--address" => {
                runtime.address = args
                    .next()
                    .and_then(|value| value.parse::<localsend::airdrop::awdl::MacAddr>().ok())
            }
            "--destination" | "-d" => destination = args.next().unwrap_or_default().into(),
            "--name" | "-n" => name = args.next().unwrap_or_default(),
            "--duration" => {
                duration = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .map(Duration::from_secs)
                    .unwrap_or(duration);
            }
            "--no-advertise" => advertise = false,
            "--send-self" => send_self = true,
            "-h" | "--help" => {
                usage();
                return;
            }
            other if other.starts_with('-') => {
                eprintln!("unknown argument: {other}");
                usage();
                std::process::exit(2);
            }
            file => files.push(file.into()),
        }
    }

    let tokio = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(tokio) => tokio,
        Err(error) => {
            eprintln!("cannot start the async runtime: {error}");
            std::process::exit(1);
        }
    };

    let status = tokio.block_on(async move {
        let mut config = NodeConfig::new(runtime, &destination, &name);
        config = config.advertise(advertise);
        let node = match Node::start(config).await {
            Ok(node) => node,
            Err(error) => {
                eprintln!("cannot start the AirDrop node: {error}");
                eprintln!("the process needs CAP_NET_RAW and CAP_NET_ADMIN, /dev/net/tun,");
                eprintln!("and an interface that is already in monitor mode");
                return 1;
            }
        };
        println!(
            "AirDrop receiver on {} (awdl0 {}), destination {}",
            node.local_addr(),
            node.link_local(),
            destination.display()
        );

        if send_self {
            if files.is_empty() {
                eprintln!("--send-self needs at least one file");
                return 2;
            }
            // Give the radio a moment to settle before the first packet.
            tokio::time::sleep(Duration::from_secs(2)).await;
            let client = match Client::new(Some(Identity::generate(&name).unwrap())) {
                Ok(client) => client.with_name(&name),
                Err(error) => {
                    eprintln!("cannot create the sender: {error}");
                    return 1;
                }
            };
            match client.send(node.local_addr(), &files).await {
                Ok(id) => println!("sent transfer {id} to ourselves"),
                Err(error) => {
                    eprintln!("self-send failed: {error}");
                    node.shutdown().await;
                    return 1;
                }
            }
        }

        let mut tick = tokio::time::interval(Duration::from_secs(5));
        tokio::select! {
            _ = tokio::time::sleep(duration) => {}
            _ = tokio::signal::ctrl_c() => {}
            _ = async {
                loop {
                    tick.tick().await;
                    let peers = node.peers();
                    if !peers.is_empty() {
                        println!("{} AirDrop peer(s):", peers.len());
                        for peer in peers {
                            println!(
                                "  {} at {:?} (flags {:#x})",
                                peer.full_name, peer.addresses, peer.flags
                            );
                        }
                    }
                }
            } => {}
        }
        node.shutdown().await;
        0
    });
    std::process::exit(status);
}

#[cfg(target_os = "linux")]
fn usage() {
    println!(
        "usage: airdrop_run [--monitor wlan0] [--tun awdl0] [--channel 149] [--hop]\n\
         \x20                  [--address MAC] [--name Linux] [--destination DIR]\n\
         \x20                  [--duration 60] [--no-advertise] [--send-self FILE...]\n\n\
         The interface must already be in monitor mode. The node advertises\n\
         _airdrop._tcp on the AWDL interface and receives on port 8771.\n\
         --send-self sends the listed files to this node's own link-local\n\
         address, which the card echoes back over the radio."
    );
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("the AirDrop node needs Linux monitor mode and TUN");
    std::process::exit(1);
}
