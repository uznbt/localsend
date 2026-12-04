//! `airdrop` subcommand: receive from, or send to, Apple AirDrop devices over
//! the AWDL link.
//!
//! This is the privileged counterpart of the rest of the CLI: the radio has to
//! be in monitor mode and the process needs `CAP_NET_RAW` and `CAP_NET_ADMIN`.
//! The subcommand configures nothing about the interface itself; taking it
//! away from NetworkManager is the caller's job, as documented in
//! `packages/core/src/airdrop/README.md`.

use super::quickshare::{alias, prompt};
use crate::Args;
use anyhow::{Context, bail};
use localsend::airdrop::awdl::RuntimeConfig;
use localsend::airdrop::client::Client;
use localsend::airdrop::discovery::Peer;
use localsend::airdrop::protocol::{self, AskRequest};
use localsend::airdrop::service::{Link, LinkConfig, Node, NodeConfig};
use localsend::airdrop::tls::Identity;
use std::net::{IpAddr, SocketAddr, SocketAddrV4, SocketAddrV6};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};

pub(super) async fn receive(
    args: &Args,
    monitor: &str,
    tun: &str,
    channel: u8,
    hop: bool,
    assume_yes: bool,
    duration: Option<u64>,
) -> anyhow::Result<()> {
    let alias = alias(args);
    let save_dir = args
        .destination
        .clone()
        .or_else(dirs::download_dir)
        .unwrap_or_else(|| PathBuf::from("."));

    let mut runtime = RuntimeConfig::new(monitor, channel);
    runtime.tun = tun.to_string();
    runtime.hop = hop;
    let mut config = NodeConfig::new(runtime, &save_dir, &alias);

    if !assume_yes {
        let (ask_tx, mut ask_rx) = mpsc::channel::<(AskRequest, oneshot::Sender<bool>)>(4);
        config.on_ask = Some(Arc::new(move |ask: AskRequest| {
            let ask_tx = ask_tx.clone();
            Box::pin(async move {
                let (response_tx, response_rx) = oneshot::channel();
                if ask_tx.send((ask, response_tx)).await.is_err() {
                    return false;
                }
                response_rx.await.unwrap_or(false)
            })
        }));
        tokio::spawn(async move {
            while let Some((ask, response)) = ask_rx.recv().await {
                println!();
                println!(
                    "{} wants to send {} file(s):",
                    ask.sender_computer_name
                        .as_deref()
                        .unwrap_or("Unknown device"),
                    ask.files.len()
                );
                for file in &ask.files {
                    println!("  {} ({} bytes)", file.file_name, file.file_size);
                }
                let accepted = prompt("Accept? [y/N] ").await;
                let _ = response.send(accepted);
            }
        });
    }

    let node = Node::start(config)
        .await
        .context("cannot start the AirDrop receiver")?;
    println!(
        "AirDrop receiver on {} (awdl0 {}), saving to {}",
        node.local_addr(),
        node.link_local(),
        save_dir.display()
    );
    println!("Visible to AirDrop senders on the AWDL link. Press Ctrl+C to stop.");

    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = async {
            match duration {
                Some(seconds) => tokio::time::sleep(Duration::from_secs(seconds)).await,
                None => std::future::pending().await,
            }
        } => {}
    }

    node.shutdown().await;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn send(
    args: &Args,
    monitor: &str,
    tun: &str,
    channel: u8,
    hop: bool,
    to: Option<String>,
    address: Option<String>,
    wait: u64,
    paths: Vec<PathBuf>,
) -> anyhow::Result<()> {
    let alias = alias(args);
    for path in &paths {
        anyhow::ensure!(path.is_file(), "Not a file: {}", path.display());
    }

    let mut runtime = RuntimeConfig::new(monitor, channel);
    runtime.tun = tun.to_string();
    runtime.hop = hop;
    let mut link_config = LinkConfig::new(runtime, &alias);
    // A sender does not need to be discoverable.
    link_config.advertise = false;
    let mut link = Link::start(link_config)
        .await
        .context("cannot start the AWDL link")?;
    println!(
        "AWDL link up: {} on {}",
        link.link_local(),
        link.local_addr()
    );

    let target = match address {
        Some(address) => parse_address(&address, link.ifindex())?,
        None => {
            let peer = wait_for_peer(&link, to.as_deref(), Duration::from_secs(wait)).await?;
            let socket = peer
                .socket_addr(link.ifindex())
                .context("the receiver advertised no usable address")?;
            println!("Sending to {} at {socket}", peer.full_name);
            socket
        }
    };

    let client = Client::new(Some(Identity::generate(&alias)?))
        .context("cannot create the AirDrop sender")?
        .with_name(&alias);
    let transfer = client
        .send(target, &paths)
        .await
        .context("the AirDrop transfer failed")?;
    println!("Sent transfer {transfer}");

    link.shutdown().await;
    Ok(())
}

/// Waits until exactly one viable receiver is visible, or the timeout expires.
async fn wait_for_peer(link: &Link, name: Option<&str>, timeout: Duration) -> anyhow::Result<Peer> {
    let deadline = Instant::now() + timeout;
    let wanted = name.map(str::to_lowercase);
    loop {
        let visible: Vec<Peer> = link.peers().into_iter().filter(Peer::is_viable).collect();
        let matching: Vec<Peer> = match &wanted {
            Some(wanted) => visible
                .iter()
                .filter(|peer| peer.full_name.to_lowercase().contains(wanted))
                .cloned()
                .collect(),
            None => visible.clone(),
        };
        match matching.len() {
            1 => return Ok(matching.into_iter().next().unwrap()),
            0 if Instant::now() < deadline => {}
            0 => {
                if visible.is_empty() {
                    bail!(
                        "no AirDrop receiver appeared within {} s; is an Apple device nearby and visible to Everyone?",
                        timeout.as_secs()
                    );
                }
                bail!(
                    "no receiver matches {:?}; visible:\n{}",
                    name.unwrap_or_default(),
                    peer_list(&visible)
                );
            }
            _ => bail!(
                "more than one receiver is visible; use --to or --address:\n{}",
                peer_list(&matching)
            ),
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

fn peer_list(peers: &[Peer]) -> String {
    peers
        .iter()
        .map(|peer| format!("  {} at {:?}", peer.full_name, peer.addresses))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Accepts `IP`, `[IP]:PORT` or `IP:PORT`. A link-local IPv6 address gets the
/// TUN interface's scope ID, without which the kernel cannot route it.
fn parse_address(value: &str, scope_id: u32) -> anyhow::Result<SocketAddr> {
    if let Ok(address) = value.parse::<SocketAddr>() {
        return Ok(address);
    }
    let ip: IpAddr = value
        .trim_matches(['[', ']'])
        .parse()
        .with_context(|| format!("not an IP address: {value}"))?;
    Ok(match ip {
        IpAddr::V6(v6) => {
            let scope = if (v6.segments()[0] & 0xffc0) == 0xfe80 {
                scope_id
            } else {
                0
            };
            SocketAddr::V6(SocketAddrV6::new(v6, protocol::PORT, 0, scope))
        }
        IpAddr::V4(v4) => SocketAddr::V4(SocketAddrV4::new(v4, protocol::PORT)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_local_address_gets_the_scope() {
        let address = parse_address("fe80::1234", 7).unwrap();
        assert_eq!(address, "[fe80::1234%7]:8771".parse().unwrap());
    }

    #[test]
    fn a_full_socket_address_is_kept() {
        let address = parse_address("[fe80::1]:9000", 7).unwrap();
        assert_eq!(address, "[fe80::1]:9000".parse().unwrap());
    }

    #[test]
    fn a_global_address_is_not_scoped() {
        let address = parse_address("2001:db8::1", 7).unwrap();
        assert_eq!(address, "[2001:db8::1]:8771".parse().unwrap());
    }
}
