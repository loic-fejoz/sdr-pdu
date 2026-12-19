# KISS Commands & Subcommands (`esp-pdu-firmware`)

`esp-pdu-firmware` implements the KISS protocol over UART0 (`115200` baud by default on ESP32 / ESP32-S3) or native USB Serial/JTAG (ESP32-C5), plus optional concurrent BLE 5.0 KISS (`--features ble-kiss`). `esp-pdu-tnc` proxies all supported KISS commands bidirectionally between TCP/WebSocket KISS clients and the firmware.

## 1. KISS Framing

Standard KISS framing (`esp-pdu-protocol`):

- `FEND = 0xC0`: Frame delimiter
- `FESC = 0xDB`: Escape byte
- `TFEND = 0xDC`: Escaped `FEND` (`0xDB 0xDC` → `0xC0`)
- `TFESC = 0xDD`: Escaped `FESC` (`0xDB 0xDD` → `0xDB`)

Each decoded frame has the form:
```text
[ TYPE_BYTE ] [ PAYLOAD ... ]
```
Only KISS port `0` (`0x00`–`0x06`) and `Return` (`0xFF`) are accepted; non-zero KISS ports and `0x0F` are ignored.

---

## 2. Standard KISS Commands

| Command | Code (`TYPE_BYTE`) | Direction | Payload | Firmware Behavior |
|---------|--------------------|-----------|---------|-------------------|
| `DataFrame` | `0x00` | Host ↔ ESP32 | `1..=250` bytes (raw PDU, no fragmentation) | TX: if `!FullDuplex && SlotTime > 0`, runs p-persistent random slot backoff (`(Persistence + 1) / 256`), waits `TxDelay`, sends via ESP-NOW to `tx_peer` (broadcast `FF:FF:FF:FF:FF:FF` by default, or unicast peer), waits `TxTail`. RX: pushes a `Status` (`0x06 0x85`) frame followed by the received PDU so the host has fresh RSSI and sender MAC. |
| `TxDelay` | `0x01` | Host → ESP32 | 1 byte (`u8`, units of 10 ms) | Sets pre-TX delay (`tx_delay_10ms`). |
| `Persistence` | `0x02` | Host → ESP32 | 1 byte (`u8`, `0..=255`) | Sets p-persistent CSMA probability threshold (`(rng & 0xFF) <= persistence`). |
| `SlotTime` | `0x03` | Host → ESP32 | 1 byte (`u8`, units of 10 ms) | Sets p-persistent CSMA slot duration (`0` disables software slot backoff). |
| `TxTail` | `0x04` | Host → ESP32 | 1 byte (`u8`, units of 10 ms) | Sets post-TX delay (`tx_tail_10ms`). |
| `FullDuplex` | `0x05` | Host → ESP32 | 1 byte (`0` = half, nonzero = full) | Stores KISS full-duplex flag. |
| `SetHardware` | `0x06` | Host ↔ ESP32 | `[ SUBCMD, ... ]` (see §3) | Configures radio parameters or reports status. |
| `Return` | `0xFF` | Host → ESP32 | Empty | Accepted as a no-op (stays in KISS mode). |

---

## 3. `SetHardware (0x06)` Subcommands

All `SetHardware` frames start with `0x06` followed by a 1-byte subcommand ID:

| Subcommand | ID | Direction | Payload after ID | Description |
|------------|----|-----------|------------------|-------------|
| `SetChannel` | `0x01` | Host → ESP32 | `ch: u8` | Sets Wi-Fi channel: `1..=6` on `band-2g` (2412–2437 MHz) or `149, 153, 157, 161, 165` on `band-5g` (5745–5825 MHz, ESP32-C5 only; non-DFS subset valid in all IARU regions). Out-of-band and DFS channels (`132..=144`) are ignored. Replies with `Status`. |
| `SetFrequencyHz` | `0x02` | Host → ESP32 | `hz: u64` (8 B big-endian) | Maps frequency in Hz to nearest legal channel for the active band (`2400_000_000..<2439_500_000` on `band-2g`, `5735_000_000..=5835_000_000` on `band-5g`). Out-of-band frequencies are ignored. Replies with `Status`. |
| `SetTxPowerQdbm` | `0x03` | Host → ESP32 | `qdbm: u8` (`8..=80`) | Sets max Wi-Fi TX power in 0.25 dBm steps (clamped to `8..=80`, i.e. `2.0..=20.0` dBm). Replies with `Status`. |
| `SetPhyRate` | `0x04` | Host → ESP32 | `rate: u8` (see §4) | Sets ESP-NOW per-peer PHY rate and protocol (`802.11b/g/n` or `802.11LR` on `band-2g`; `802.11a/ac/ax` with HT20 MCS0–7 on `band-5g`, rejecting `802.11b` and `802.11LR`). Replies with `Status`. |
| `GetStatus` | `0x05` | Host → ESP32 | None | Requests current radio status. Replies with `Status`. |
| `SetPeerMac` | `0x07` | Host → ESP32 | `mac: [u8; 6]` | Sets TX destination MAC (`FF:FF:FF:FF:FF:FF` for broadcast, or a unicast MAC registered as an unencrypted peer) and re-applies the active PHY rate to the peer. RX always accepts both broadcast and unicast-to-us. Replies with `Status`. |
| `GetPeerMac` | `0x08` | Host → ESP32 | None | Requests the active TX destination peer MAC. Replies with `PeerMac (0x88)`. |
| `SetUartBaud` | `0x09` | Host → ESP32 | `baud: u32` (4 B BE) | Switches UART0 baud rate (`9600`..`921600`) after flushing the `Status` reply on ESP32/ESP32-S3. Accepted as a harmless no-op on ESP32-C5 native USB Serial/JTAG. |
| `Status` | `0x85` | ESP32 → Host | 18 bytes (see below) | Emitted on boot, after any `SetHardware` command except `GetPeerMac`, and before each RX `DataFrame`. |
| `PeerMac` | `0x88` | ESP32 → Host | `mac: [u8; 6]` | Response to `GetPeerMac (0x08)` containing the active 6-byte TX peer MAC. |

### `Status (0x85)` Payload Layout (18 bytes after `0x06 0x85`)

| Offset | Field | Type | Description |
|--------|-------|------|-------------|
| 0 | `channel` | `u8` | Active Wi-Fi channel (`1..=6` on `band-2g`, `149..=165` on `band-5g`) |
| 1 | `tx_power_qdbm` | `u8` | Active TX power in 0.25 dBm units (`8..=80`) |
| 2 | `phy_rate` | `u8` | Active `PhyRate` code (see §4) |
| 3..7 | `rx_count` | `u32` BE | Total ESP-NOW PDUs received |
| 7..11 | `tx_count` | `u32` BE | Total ESP-NOW PDUs transmitted |
| 11 | `last_rssi` | `i8` | RSSI in dBm of the last received ESP-NOW frame |
| 12..18 | `last_src_mac` | `[u8; 6]` | Sender's 802.11 MAC address for the last received ESP-NOW frame |

> [!WARNING]
> **Channel & Country Code Modification Warning:** Firmware explicitly configures France (`CountryInfo::from(*b"FR")`). Do **not** expand `band-5g` to channels `132..=144` (DFS / adjacent to `5600–5650 MHz` weather radar / overlaps IARU Region 1 satellite uplink & narrowband calling `5650–5680 MHz` / ch `144` crosses the `5725 MHz` ETSI boundary; ESP32-C5 has **no** active DFS radar detection) or `169` (spills past `5850 MHz`), or `band-2g` past ch `6` (spills past `2450 MHz`), unless you have verified local licensing, bandplans, EIRP limits, and regulatory compliance.

---

## 4. `PhyRate` Codes (`SetPhyRate 0x04`)

| Code | Name | CLI (`--phy-rate`) | Mode |
|------|------|--------------------|------|
| `0x00` | `Rate1ML` | `1m` | 802.11b 1 Mbps (Long Preamble, default on `band-2g`) |
| `0x01` | `Rate2ML` | `2m` | 802.11b 2 Mbps |
| `0x02` | `Rate5_5ML` | `5.5m` | 802.11b 5.5 Mbps |
| `0x03` | `Rate11ML` | `11m` | 802.11b 11 Mbps |
| `0x04`–`0x0B` | `Rate6M`..`Rate54M` | `6m`, `9m`, `12m`, `18m`, `24m`, `36m`, `48m`, `54m` | 802.11g ERP-OFDM (`band-2g`) / 802.11a OFDM (`band-5g`) |
| `0x10`–`0x17` | `RateMcs0Lgi`..`RateMcs7Lgi` | `mcs0`..`mcs7` | 802.11n HT-OFDM (Long GI) |
| `0x20` | `RateLr512K` | `lr` / `lr-512k` | Espressif 802.11LR 512 kbps |
| `0x21` | `RateLr250K` | `lr-250k` | Espressif 802.11LR 250 kbps |

> **Note on Long-Range (`802.11LR`) mode:** Selecting `lr-512k` or `lr-250k` switches the 2.4 GHz Wi-Fi interface exclusively to `Protocol::LR`. Both endpoints must configure an `802.11LR` rate to communicate with each other. `802.11b` and `802.11LR` are rejected on `band-5g` builds (default is `6m` 802.11a OFDM).

---

## 5. Concurrent BLE KISS Transports (`--features ble-kiss`)

When compiled with `ble-kiss`, the firmware exposes two GATT services simultaneously (advertising `ESP-PDU`, GAP name `ESP-PDU-XXXX`) and fans out all `Status` and RX `DataFrame` packets to both USB/UART and any subscribed BLE TX characteristic. Both USB and BLE can issue any KISS command including `SetHardware`:

- **Mobilinkd BLE KISS Service** (`00000001-ba2a-46c9-ae49-01b0961f68bb`, advertised in primary adv data):
  - RX (`00000002-ba2a-46c9-ae49-01b0961f68bb`): Write / Write Without Response
  - TX (`00000003-ba2a-46c9-ae49-01b0961f68bb`): Notify (chunked to `att_mtu - 3`)
- **Nordic UART Service / NUS** (`6e400001-b5a3-f393-e0a9-e50e24dcca9e`, advertised in scan response):
  - RX (`6e400002-b5a3-f393-e0a9-e50e24dcca9e`): Write / Write Without Response
  - TX (`6e400003-b5a3-f393-e0a9-e50e24dcca9e`): Notify (chunked to `att_mtu - 3`)

On ESP32-C5, USB Serial/JTAG TX writes time out after 50 ms so a disconnected USB host never blocks ESP-NOW RX or BLE KISS traffic. `SetUartBaud` is ignored when received over BLE so wireless clients cannot disrupt a host UART link. By default `ble-kiss` operates without BLE pairing/bonding for Mobilinkd/APRS app compatibility; enable the `ble-encrypted` feature to request non-bonded Just Works LESC encryption (protects against passive eavesdropping only — no MITM — and avoids stale-bond lockouts after reboot), reject unencrypted RX and TX CCCD writes with `INSUFFICIENT_ENCRYPTION`, and suppress TX notifications until encrypted.
