//! End-to-end run of the Quick Share transfer over loopback: a real listener,
//! the real handshake and the real framing, with the consent answered by the
//! test instead of a user.

#![cfg(feature = "quickshare")]

use localsend::quickshare::client::{self, SendConfig, SendEvent, SendItem};
use localsend::quickshare::proto::consts;
use localsend::quickshare::server::{Decision, QuickShareServer, ServerConfig, ServerEvent};
use localsend::quickshare::{random_endpoint_id, QuickShareDevice};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn sends_a_file_and_a_text_message() {
    let directory = temp_dir("e2e");
    tokio::fs::create_dir_all(&directory).await.unwrap();

    let (event_tx, mut event_rx) = mpsc::channel(32);
    let server = QuickShareServer::start(ServerConfig {
        alias: "Phone".to_string(),
        device_type: consts::DEVICE_PHONE,
        port: 0,
        save_dir: directory.join("incoming"),
        event_tx,
    })
    .await
    .unwrap();

    let receiver = tokio::spawn(async move {
        let mut received = Vec::new();
        while let Some(event) = event_rx.recv().await {
            match event {
                ServerEvent::Introduction { files, respond, .. } => {
                    assert!(!files.is_empty());
                    let _ = respond.send(Decision::Accept);
                }
                ServerEvent::FileReceived { file, .. } => received.push(file),
                ServerEvent::Completed { .. } => break,
                ServerEvent::Failed { error, .. } => panic!("the receiver failed: {error}"),
                _ => {}
            }
        }
        received
    });

    let name = "report.csv";
    let contents = vec![b'x'; 700 * 1024];
    let source = directory.join(name);
    tokio::fs::write(&source, &contents).await.unwrap();
    let text = "https://example.com/a?b=c";

    let device = QuickShareDevice {
        endpoint_id: "aB3x".to_string(),
        name: "Phone".to_string(),
        device_type: consts::DEVICE_PHONE,
        addresses: vec![std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)],
        port: server.port(),
        last_seen: SystemTime::now(),
    };

    let (send_tx, mut send_rx) = mpsc::channel(64);
    let sending = client::send(
        SendConfig {
            alias: "Laptop".to_string(),
            device_type: consts::DEVICE_LAPTOP,
            endpoint_id: random_endpoint_id(),
            items: vec![SendItem::File(source), SendItem::Text(text.to_string())],
        },
        &device,
        Some(send_tx),
        CancellationToken::new(),
    );

    let sent = timeout(Duration::from_secs(30), sending)
        .await
        .expect("the send finishes");
    assert!(sent.is_ok(), "the send failed: {sent:?}");

    let mut finished = false;
    let mut last_transferred = 0;
    while let Some(event) = send_rx.recv().await {
        match event {
            SendEvent::Connected { pin, .. } => assert_eq!(pin.len(), 4),
            SendEvent::Progress { transferred, .. } => last_transferred = transferred,
            SendEvent::Finished => {
                finished = true;
                break;
            }
            SendEvent::Failed(error) => panic!("the sender failed: {error}"),
        }
    }
    assert!(finished);
    assert_eq!(last_transferred as usize, contents.len() + text.len());

    let received = timeout(Duration::from_secs(30), receiver)
        .await
        .expect("the receiver finishes")
        .unwrap();
    assert_eq!(received.len(), 2);

    let file = received
        .iter()
        .find(|file| file.name == name)
        .expect("the file arrived");
    assert_eq!(tokio::fs::read(&file.path).await.unwrap(), contents);

    let text_file = received
        .iter()
        .find(|file| file.name != name)
        .expect("the text arrived");
    assert_eq!(
        tokio::fs::read_to_string(&text_file.path).await.unwrap(),
        text
    );

    server.stop().await;
    tokio::fs::remove_dir_all(&directory).await.unwrap();
}

fn temp_dir(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "localsend-quickshare-{label}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ))
}
