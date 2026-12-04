//! `quickshare` subcommand: receive from, or send to, devices that speak the
//! Google Quick Share (Nearby Share) LAN protocol instead of LocalSend v2.

use super::sending;
use crate::{Args, DeviceType};
use anyhow::{Context, bail};
use localsend::quickshare::client::{self, SendConfig, SendEvent, SendItem};
use localsend::quickshare::discovery::{DiscoveryConfig, DiscoveryEvent, QuickShareDiscovery};
use localsend::quickshare::proto::consts;
use localsend::quickshare::server::{Decision, QuickShareServer, ServerConfig, ServerEvent};
use localsend::quickshare::{QuickShareDevice, random_endpoint_id};
use std::io::{BufRead, Write};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// How long `send` waits for the mDNS answer when `--address` was not given.
const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(8);

pub(super) async fn receive(
    args: &Args,
    port: u16,
    device_type: DeviceType,
    assume_yes: bool,
) -> anyhow::Result<()> {
    let alias = alias(args);
    let save_dir = args
        .destination
        .clone()
        .or_else(dirs::download_dir)
        .unwrap_or_else(|| PathBuf::from("."));

    let (event_tx, mut event_rx) = mpsc::channel(32);
    let server = QuickShareServer::start(ServerConfig {
        alias: alias.clone(),
        device_type: device_type.code(),
        port,
        save_dir: save_dir.clone(),
        event_tx,
    })
    .await
    .context("cannot start the Quick Share receiver")?;
    println!(
        "Quick Share receiver {:?} listening on port {}, saving to {}",
        alias,
        server.port(),
        save_dir.display()
    );

    let endpoint_id = random_endpoint_id();
    let discovery = QuickShareDiscovery::start(DiscoveryConfig {
        alias: alias.clone(),
        device_type: device_type.code(),
        port: server.port(),
        endpoint_id,
        event_tx: None,
        advertise: true,
    })
    .await;
    match &discovery {
        Ok(_) => println!("Visible to Quick Share senders on this network."),
        Err(error) => eprintln!(
            "mDNS advertisement failed: {error} (a sender can still connect to port {} directly)",
            server.port()
        ),
    }
    println!("Press Ctrl+C to stop.");

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            event = event_rx.recv() => match event {
                Some(event) => handle_event(event, assume_yes).await,
                None => break,
            },
        }
    }

    if let Ok(discovery) = discovery {
        discovery.stop().await;
    }
    server.stop().await;
    Ok(())
}

async fn handle_event(event: ServerEvent, assume_yes: bool) {
    match event {
        ServerEvent::Listening { .. } => {}
        ServerEvent::Introduction {
            peer,
            pin,
            files,
            respond,
            ..
        } => {
            println!();
            println!(
                "{} wants to send {} item(s). PIN: {pin}",
                peer.name,
                files.len()
            );
            for file in &files {
                println!("  {} ({} bytes)", file.name, file.size);
            }
            let accepted = if assume_yes {
                true
            } else {
                prompt("Accept? [y/N] ").await
            };
            let _ = respond.send(if accepted {
                Decision::Accept
            } else {
                Decision::Reject
            });
        }
        ServerEvent::Progress {
            transferred, total, ..
        } => {
            if let Some(percent) = percent(transferred, total) {
                print!("\rReceiving {percent}%");
                let _ = std::io::stdout().flush();
            }
        }
        ServerEvent::FileReceived { file, .. } => {
            println!("\rReceived {} -> {}", file.name, file.path.display());
        }
        ServerEvent::Completed { .. } => println!("Transfer complete."),
        ServerEvent::Failed { error, .. } => eprintln!("Transfer failed: {error}"),
    }
}

pub(super) async fn send(
    args: &Args,
    to: Option<String>,
    address: Option<String>,
    text: Option<String>,
    paths: Vec<PathBuf>,
) -> anyhow::Result<()> {
    let items = build_items(text, paths)?;
    let device = match address {
        Some(address) => device_at(&address)?,
        None => discover(to.as_deref()).await?,
    };

    println!("Sending {} item(s) to {:?}", items.len(), device.name);
    let (event_tx, mut event_rx) = mpsc::channel(64);
    let reporter = tokio::spawn(async move {
        let mut shown = 0u64;
        while let Some(event) = event_rx.recv().await {
            match event {
                SendEvent::Connected { pin, .. } => {
                    println!("Connected. The receiver shows PIN {pin}.");
                }
                SendEvent::Progress { transferred, total } => {
                    if let Some(percent) = percent(transferred, total)
                        && percent != shown
                    {
                        print!("\rSending {percent}%");
                        let _ = std::io::stdout().flush();
                        shown = percent;
                    }
                }
                SendEvent::Finished => println!("\rSent."),
                SendEvent::Failed(error) => eprintln!("\rSend failed: {error}"),
            }
        }
    });

    let result = client::send(
        SendConfig {
            alias: alias(args),
            device_type: device_type_of(args),
            endpoint_id: random_endpoint_id(),
            items,
        },
        &device,
        Some(event_tx),
        CancellationToken::new(),
    )
    .await;
    let _ = reporter.await;

    result.map_err(|error| anyhow::anyhow!("{error}"))
}

fn build_items(text: Option<String>, paths: Vec<PathBuf>) -> anyhow::Result<Vec<SendItem>> {
    if let Some(text) = text {
        let text = sending::read_text(&text)?;
        return Ok(vec![SendItem::Text(
            String::from_utf8_lossy(&text).to_string(),
        )]);
    }

    let mut items = Vec::new();
    for path in paths {
        anyhow::ensure!(
            path.is_file() || path.is_dir(),
            "Not a file or directory: {}",
            path.display()
        );
        if path.is_file() {
            items.push(SendItem::File(path));
            continue;
        }
        for entry in walkdir::WalkDir::new(&path).follow_links(false) {
            let entry = entry.with_context(|| format!("cannot walk {}", path.display()))?;
            if entry.file_type().is_file() {
                items.push(SendItem::File(entry.into_path()));
            }
        }
    }
    anyhow::ensure!(!items.is_empty(), "Nothing to send");
    Ok(items)
}

async fn discover(target: Option<&str>) -> anyhow::Result<QuickShareDevice> {
    let Some(target) = target else {
        bail!("Pass --to <name> to pick a discovered device, or --address <ip:port>");
    };

    let (event_tx, mut event_rx) = mpsc::channel(32);
    let discovery = QuickShareDiscovery::start(DiscoveryConfig {
        alias: hostname(),
        device_type: consts::DEVICE_LAPTOP,
        port: 0,
        endpoint_id: random_endpoint_id(),
        event_tx: Some(event_tx),
        advertise: false,
    })
    .await
    .context("cannot start mDNS discovery")?;
    println!(
        "Looking for {:?} for {}s ...",
        target,
        DISCOVERY_TIMEOUT.as_secs()
    );

    let mut found = None;
    let deadline = tokio::time::sleep(DISCOVERY_TIMEOUT);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => break,
            event = event_rx.recv() => match event {
                Some(DiscoveryEvent::Found(device)) => {
                    if matches_target(&device, target) {
                        println!(
                            "  connecting to {}:{}",
                            device
                                .dial_address()
                                .map(|address| address.to_string())
                                .unwrap_or_else(|| "?".to_string()),
                            device.port
                        );
                        found = Some(device);
                        break;
                    }
                    println!(
                        "  saw {:?} (endpoint ID {}, addresses {:?}, port {})",
                        device.name, device.endpoint_id, device.addresses, device.port
                    );
                }
                Some(DiscoveryEvent::Failed(error)) => {
                    discovery.stop().await;
                    bail!("mDNS discovery failed: {error}");
                }
                Some(DiscoveryEvent::Lost { .. }) | None => {}
            },
        }
    }
    discovery.stop().await;

    found.ok_or_else(|| {
        anyhow::anyhow!(
            "no Quick Share device matched {target:?}; pass --address <ip:port> to connect directly"
        )
    })
}

fn matches_target(device: &QuickShareDevice, target: &str) -> bool {
    let target = target.trim();
    device.endpoint_id.eq_ignore_ascii_case(target)
        || device.name.eq_ignore_ascii_case(target)
        || device
            .name
            .to_ascii_lowercase()
            .contains(&target.to_ascii_lowercase())
        || device
            .addresses
            .iter()
            .any(|address| address.to_string() == target)
}

fn device_at(address: &str) -> anyhow::Result<QuickShareDevice> {
    let address: SocketAddr = address
        .parse()
        .with_context(|| format!("invalid address {address:?}, expected ip:port"))?;
    Ok(QuickShareDevice {
        endpoint_id: "0000".to_string(),
        name: address.ip().to_string(),
        device_type: 0,
        addresses: vec![address.ip()],
        port: address.port(),
        last_seen: SystemTime::now(),
    })
}

pub(super) fn alias(args: &Args) -> String {
    args.alias.clone().unwrap_or_else(hostname)
}

fn device_type_of(args: &Args) -> i32 {
    match args.command {
        Some(crate::Command::QuickShare {
            command: crate::QuickShareCommand::Send { device_type, .. },
        }) => device_type.code(),
        _ => consts::DEVICE_LAPTOP,
    }
}

fn hostname() -> String {
    let hostname = gethostname::gethostname().to_string_lossy().to_string();
    if hostname.is_empty() {
        "LocalSend".to_string()
    } else {
        hostname
    }
}

pub(super) async fn prompt(question: &str) -> bool {
    let question = question.to_string();
    tokio::task::spawn_blocking(move || {
        print!("{question}");
        let _ = std::io::stdout().flush();
        let mut answer = String::new();
        match std::io::stdin().lock().read_line(&mut answer) {
            Ok(_) => matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes"),
            Err(_) => false,
        }
    })
    .await
    .unwrap_or(false)
}

fn percent(transferred: u64, total: u64) -> Option<u64> {
    (total > 0).then(|| (transferred.saturating_mul(100) / total).min(100))
}

trait DeviceTypeCode {
    fn code(self) -> i32;
}

impl DeviceTypeCode for DeviceType {
    fn code(self) -> i32 {
        match self {
            DeviceType::Phone => consts::DEVICE_PHONE,
            DeviceType::Tablet => consts::DEVICE_TABLET,
            DeviceType::Laptop => consts::DEVICE_LAPTOP,
        }
    }
}
