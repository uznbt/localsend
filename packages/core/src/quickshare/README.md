# Quick Share (Nearby Share) LAN transport

Google Quick Share is a separate protocol from LocalSend v2. Devices that run
it — Android, Windows, ChromeOS — do not answer LocalSend's multicast or HTTP
requests, so supporting them needs a second discovery and transport stack. This
module is that stack, self-contained behind the `quickshare` Cargo feature.

```bash
cargo test  -p localsend --features quickshare quickshare
cargo clippy -p localsend --features quickshare
```

## What it does

| Piece | Implementation |
|-------|----------------|
| Discovery | mDNS `_FC9F5ED42C8A._tcp`, endpoint info in the `n` TXT record (`endpoint.rs`, `discovery.rs`) |
| Connection | Plain TCP, 4-byte big-endian framing, 5 MiB frame cap (`frame.rs`) |
| Handshake | UKEY2: P-256 ECDH, SHA-512 commitment, HKDF-SHA256 (`crypto.rs`) |
| Encryption | `SecureMessage`: AES-256-CBC + HMAC-SHA256, per-direction sequence numbers (`crypto.rs`) |
| Transfer | Nearby Connections `PayloadTransferFrame`s, 512 KiB chunks (`connection.rs`) |
| Sharing layer | `PairedKeyEncryption`/`PairedKeyResult`, `Introduction`, `ConnectionResponse`, files and text (`server.rs`, `client.rs`) |
| User consent | `ServerEvent::Introduction` carries a oneshot the application answers; 120 s timeout rejects |

The pair shows the same 4-digit PIN on both screens, derived from the UKEY2
authentication key, and the receiver confirms the transfer.

```rust
let (event_tx, mut event_rx) = tokio::sync::mpsc::channel(16);
let server = QuickShareServer::start(ServerConfig {
    alias: "Laptop".into(),
    device_type: consts::DEVICE_LAPTOP,
    port: 53318,
    save_dir: "/tmp/incoming".into(),
    event_tx,
})
.await?;

while let Some(ServerEvent::Introduction { respond, .. }) = event_rx.recv().await {
    respond.send(Decision::Accept)?;
}
```

## Android interoperability notes

These details of the wire format cannot be guessed from the protos alone but
are required to talk to a stock Android peer. All of them were found by
capturing the failure (`Ukey2Alert`, then a frame that would not decode) and
confirming the behaviour against NearDrop, Bada and the UKEY2 sources:

- **P-256 coordinates are signed BigInteger encodings.** `BigInteger.toByteArray()`
  drops leading zeros and prepends `0x00` when the high bit is set, so a
  coordinate is 31–33 bytes, not the raw 32. Sending the raw form makes Android
  reject the key with `BAD_PUBLIC_KEY`: *"Point encoding must use only
  non-negative integers"*.
- **Both sides send a plaintext `ConnectionResponse`.** The initiator answers
  right after its UKEY2 `ClientFinish`, before any `SecureMessage`; the
  responder reads that first, then answers with its own. Only afterwards does
  the encrypted channel start.
- **The responder closes the transfer.** After the last payload chunk the
  receiver sends an encrypted `Disconnection` frame. Without it the sender
  stays on "sending" at 100% forever.
- **Attachment IDs must be set.** `FileMetadata.id` and `TextMetadata.id` are
  the receiver's bookkeeping keys. Leaving them at the proto default (0) makes
  Android accept the bytes and then fail the transfer at 100%, because it
  cannot map the arrival back to the announced attachment. They are set to the
  same non-zero value as `payload_id`.
- **`IntroductionFrame.use_case` must be `NEARBY_SHARE`.** Android uses it to
  route the transfer through the normal Quick Share receive path.
- **The sender's teardown depends on the receiver's safe-to-disconnect
  version.** A receiver that advertises version 1 is sent a
  `Disconnection{request_safe_to_disconnect=true}` and the sender then waits
  for the receiver's ack (or its own close) instead of dropping the socket
  under the finalize step; a receiver that closes without confirming is
  reported as a failure, because that is exactly what "100% then failed" looks
  like from the other side. A version-0 receiver must be allowed to close
  first, because it treats a sender-initiated disconnect as a failed transfer.
  The sender also advertises version 1, answers the receiver's requests, and
  fills `multiplex_socket_bitmask=0` — some OEM receivers check both fields
  before they accept the connection.
- **FILE payload headers carry the file name.** Android names the spooled file
  from `PayloadHeader.file_name`; the introduction name alone is not enough
  for every receiver.
- **ALERT frames may be bare.** Android sends a `Ukey2Alert` body as the frame
  itself instead of wrapping it in a `Ukey2Message`, so an unknown message type
  is parsed as an alert before it is reported as a protocol error.

## CLI

The CLI exposes both sides for interoperability testing:

```bash
# Receiver; prints the PIN and asks before accepting
localsend-cli quickshare receive --port 53318

# Sender, by mDNS alias or directly
localsend-cli quickshare send --to "Pixel" ./photo.jpg
localsend-cli quickshare send --address 192.168.1.20:53318 ./photo.jpg
localsend-cli quickshare send --to "Pixel" --text "hello"
```

## Deliberate limits

- **No pairing.** The paired-key exchange always answers `UNABLE`, so every
  transfer needs the receiver's confirmation. Phone-number pairing, QR-code
  handshakes and the certificate-based pairing of the Windows build are not
  implemented.
- **Wi-Fi LAN only.** No BLE/Bluetooth discovery, Wi-Fi Aware, Wi-Fi Direct,
  hotspot or WebRTC. Android only advertises over mDNS while the Quick Share
  sheet is open, which is enough for the LAN path.
- **No bandwidth upgrade.** Files stay on the initial TCP connection.
- **Text is written to disk.** Received text content is saved as a `.txt` file
  instead of being opened or placed in the clipboard; text received from a
  phone is otherwise indistinguishable from a file payload.
- **Streams and app payloads** (`stream_metadata`, `app_metadata`, Wi-Fi
  credentials) are parsed but not acted on.

## Provenance

The wire format is implemented from the canonical protos of
[`google/nearby`](https://github.com/google/nearby) and
[`google/ukey2`](https://github.com/google/ukey2) (Apache-2.0), with the
sequence of frames cross-checked against
[NearDrop](https://github.com/grishka/NearDrop) (Unlicense). No GPL or
unlicensed implementation was copied.
