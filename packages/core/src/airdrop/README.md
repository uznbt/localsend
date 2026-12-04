# AirDrop over AWDL

AirDrop is not a TCP/IP protocol that happens to be closed; it runs on **AWDL**
(Apple Wireless Direct Link), a peer-to-peer link layer Apple implements with
raw 802.11 frames. An iPhone never shows up in LocalSend's multicast or HTTP
discovery because it is not on the infrastructure network at all. Reaching it
needs two layers:

1. **AWDL** — the link layer in this directory: action frames, master election,
   synchronisation, channel sequence and a monitor-mode transport.
2. **AirDrop** — mDNS (`_airdrop._tcp`), the HTTPS endpoints (`/Discover`,
   `/Ask`, `/Upload`) and CPIO archives. Not implemented yet.

The module sits behind the `airdrop` Cargo feature and does not touch the
LocalSend v2 protocol.

```bash
cargo test  -p localsend --features airdrop airdrop
cargo clippy -p localsend --features airdrop
```

## Status

| Piece | State |
|-------|-------|
| 802.11 action/data framing, LLC/SNAP, radiotap | done, unit tested |
| AWDL TLVs (sync, election v1/v2, channel sequence, data path, ARPA, version) | done, unit tested |
| Master election and sync/EAW clock | done, unit tested |
| Monitor-mode transport (`AF_PACKET`) | done, needs `CAP_NET_RAW` |
| Channel control via nl80211 | done, needs `CAP_NET_ADMIN`; the hopping scheduler is not written yet |
| TUN device (`awdl0`), EUI-64 addresses, IPv6 framing | done, needs `CAP_NET_ADMIN`; the runtime loop is not wired yet |
| mDNS `_airdrop._tcp`, `/Discover`, `/Ask`, `/Upload`, CPIO | not yet |

Hardware probe (validated on an Intel 8265 with `iwlwifi`):

```bash
cargo run -p localsend --features airdrop --example awdl_probe -- \
  --interface mon0 --channel 6
```

The probe tunes the interface through nl80211 (`SET_WIPHY`, read back with
`GET_INTERFACE`), injects a probe request (control) and a periodic
synchronisation frame with the same TLVs macOS sends, then reads the interface
back. A card that injects echoes its own frames, which exercises radiotap, the
802.11 header, the AWDL body and every TLV without needing an Apple device.

On `iwlwifi` a dedicated monitor interface created next to the associated
uplink receives but does not transmit reliably; the probe then reports that
only the control frame came back. Taking the uplink over works:

```bash
# save the connection name first, then:
sudo nmcli device set wlan0 managed no
sudo ip link set wlan0 down
sudo iw dev wlan0 set type monitor
sudo ip link set wlan0 up
cargo run -p localsend --features airdrop --example awdl_probe -- \
  --interface wlan0 --channel <current channel>
# restore:
sudo ip link set wlan0 down
sudo iw dev wlan0 set type managed
sudo ip link set wlan0 up
sudo nmcli device set wlan0 managed yes
sudo nmcli connection up <connection name>
```

That run echoed 5/5 control frames and 10/10 AWDL frames, and decoded all
seven TLVs of the synchronisation frame.

The data path example creates `awdl0`, assigns the link-local address EUI-64
derives from the AWDL address, and moves packets between the kernel and the
monitor interface:

```bash
sudo awdl_tun --interface awdl0 --monitor wlan0 --channel 149
# in another shell, generate IPv6 traffic:
ping -6 -I awdl0 fe80::1234
```

With `--peer` left at its default (the monitor's own address) the card echoes
the injected frames, so the unwrap path runs too. The last run moved 38 kernel
packets (mDNS, MLD and neighbour solicitations) out and got all 38 back.

## Wire format

An AWDL action frame is a plain 802.11 management frame (subtype action) whose
body starts with category 127, Apple's OUI `00:17:f2`, type 8, version 1.0 and
the frame subtype (`0` periodic synchronisation, `3` master indication),
followed by TLVs. Every TLV is a one-byte type, a little-endian length that
does **not** include the type and length bytes, and the value. `addr3` is
always the AWDL BSSID `00:25:00:ff:94:73`.

Data frames are 802.11 data frames with an LLC/SNAP header (`aa aa 03`,
`00:17:f2`, protocol `0x0800`) followed by an AWDL data header: magic `0x0403`
(little-endian), a 16-bit sequence number, two bytes of padding and the
ethertype of the payload (big-endian, IPv6 in practice).

Time is measured in 802.11 time units (1 TU = 1024 µs). Nodes follow the
master's clock; an availability window (AW) is 16 TU and the default presence
mode groups four AWs into an extended availability window (EAW). The channel
sequence has 16 slots and advances once per EAW, which is how every node ends
up on the same channel at the same time. Slots 0 and 10 are the multicast
slots (mDNS lives there).

Master election is a tree: each node advertises the master it follows, its
distance to that master and a counter/metric pair. The highest counter wins,
then the highest metric, then the shortest path, then the highest address.

## Provenance and licensing

This is an independent Rust implementation. The wire format was derived from
the published AWDL description (the OWL paper and its public frame
documentation) and cross-checked against the AWDL dissectors; no GPL code from
OWL, OpenDrop or `opendrop-rs` was copied, which keeps the module compatible
with LocalSend's Apache-2.0 license. Protocol constants and frame layouts are
facts, not copyrightable expression.

## Requirements and limits

- Linux only for now: the transport uses `AF_PACKET` on a monitor interface.
- Root or `CAP_NET_RAW`; the interface must already be in monitor mode.
- Monitor mode plus injection is hardware dependent. Intel cards are known to
  be flaky at injection; the probe is the first thing to run on a new card.
- The Wi-Fi card cannot be associated and on an arbitrary AWDL channel at the
  same time, so a real run needs channel hopping and will interrupt the uplink
  during the availability windows. The transport deliberately leaves that to
  the caller until the scheduler exists.
