# `esp-pdu-firmware`

Embassy (`esp-rtos`) + `esp-hal 1.2.3` + `esp-radio 1.0.0-beta.1` firmware implementing an **unencrypted ESP-NOW KISS PDU TNC** for amateur radio operation on:

- **ESP32** (`ESP-WROOM-32`) — French 2.4 GHz amateur band (`band-2g`)
- **ESP32-S3** (`Heltec WiFi Kit 32 V3.1`) — French 2.4 GHz amateur band (`band-2g`)
- **ESP32-C5** (dual-band RISC-V) — French 2.4 GHz (`band-2g`) or 6 cm / 5.6 GHz (`band-5g`), with optional concurrent **BLE 5.0 KISS** (`ble-kiss`)

All builds are compatible with [`esp-pdu-tnc`](../esp-pdu-tnc/README.md). Protocol and hardware subcommands are documented in [KISS_COMMANDS.md](./KISS_COMMANDS.md), and the RF/PHY/frame format is in [OVER_THE_AIR.md](../esp-pdu-tnc/OVER_THE_AIR.md).

---

## 1. Hardware & Serial Mapping

| Chip Feature | Tested Board | Host Serial Transport | Target Triple | Rust Toolchain |
|--------------|--------------|-----------------------|---------------|----------------|
| `esp32` | ESP-WROOM-32 | UART0 (`TX=GPIO1`, `RX=GPIO3`, 115200 default) | `xtensa-esp32-none-elf` | `+esp` (Xtensa `>= 1.95.0`) |
| `esp32s3` | Heltec WiFi Kit 32 V3.1 | UART0 (`TX=GPIO43`, `RX=GPIO44`, 115200 default) | `xtensa-esp32s3-none-elf` | `+esp` (Xtensa `>= 1.95.0`) |
| `esp32c5` | ESP32-C5 dev board (8 MB) | Native USB Serial/JTAG (`USB_DEVICE`) | `riscv32imac-unknown-none-elf` | `nightly` (`>= 1.95.0`) + `rust-src` |

> **Note:** On `esp32c5`, the native USB Serial/JTAG controller ignores UART baud rate (`SetUartBaud` is accepted as a harmless no-op) and re-enumerates its `/dev/ttyACM*` node when reset by `espflash`.

---

## 2. Composable Cargo Features

Builds are composed from three orthogonal feature groups (compile-time checks reject invalid combinations):

| Group | Features | Rule |
|-------|----------|------|
| Chip | `esp32`, `esp32s3`, `esp32c5` | Pick **exactly one** |
| Band (RF lock) | `band-2g`, `band-5g` | Pick **exactly one** (`band-5g` requires `esp32c5`) |
| Wireless Host | `ble-kiss`, `ble-encrypted` | Optional; `ble-kiss` adds concurrent BLE 5.0 KISS GATT server (`esp-radio/ble`, `esp-radio/coex`, `trouble-host`); `ble-encrypted` requests non-bonded Just Works LESC encryption, rejects unencrypted RX and TX CCCD writes, and suppresses TX notifications until encrypted |

Default features are `["esp32s3", "band-2g"]`. Always pass `--no-default-features` when picking a specific variant.

Because the RF band is locked at compile time, a `band-5g` build will reject 2.4 GHz channels/frequencies as well as 802.11b and 802.11LR rates, and a `band-2g` build will reject 5.6 GHz channels/frequencies. This helps avoid transmitting on the wrong band for an attached single-band antenna or PA.

---

## 3. Prerequisites & Toolchain Setup

Run the helper script from the repository root (no root required):

```bash
./scripts/install-esp-toolchain.sh
source ~/export-esp.sh
```

This installs/checks:
- Nightly Rust `>= 1.95.0` and `rust-src` component (required for `[unstable] build-std = ["alloc", "core"]` in `.cargo/config.toml`)
- `riscv32imac-unknown-none-elf` target (for `esp32c5`)
- Xtensa `+esp` toolchain `>= 1.95.0` via `espup` (for `esp32` and `esp32s3`)
- `espflash 4.7.0` (required for `esp-bootloader-esp-idf` app descriptors and `esp32c5`)

> **Important:** The repository's Cargo config may redirect build outputs via `CARGO_TARGET_DIR` (e.g. `/tmp/cargo-target`). Pass the actual path to `espflash flash` if `target/...` is not inside `esp-pdu-firmware/`.

---

## 4. Build & Flash by Use Case

> **Tip:** To flash prebuilt firmware directly from your browser (via Web Serial) without installing the Rust toolchain, visit **[https://w.fejoz.net/sdr-pdu/](https://w.fejoz.net/sdr-pdu/)**.

Run these commands from `esp-pdu-firmware/`:

### A. ESP32-C5 — 5.6 GHz (6 cm band) + Concurrent BLE KISS

Recommended dual-interface firmware for phones/tablets over BLE **and** host PC over USB simultaneously:

```bash
cargo build --release --target riscv32imac-unknown-none-elf \
  --no-default-features --features esp32c5,band-5g,ble-kiss
espflash flash --port /dev/ttyACM1 target/riscv32imac-unknown-none-elf/release/esp-pdu-firmware
```

### B. ESP32-C5 — 5.6 GHz (USB KISS only)

Smaller footprint when Bluetooth is not needed:

```bash
cargo build --release --target riscv32imac-unknown-none-elf \
  --no-default-features --features esp32c5,band-5g
espflash flash --port /dev/ttyACM1 target/riscv32imac-unknown-none-elf/release/esp-pdu-firmware
```

### C. ESP32-C5 — 2.4 GHz (interop with ESP32 / ESP32-S3)

On par with the existing 2.4 GHz firmware (add `,ble-kiss` if you also want concurrent BLE):

```bash
# USB KISS only
cargo build --release --target riscv32imac-unknown-none-elf \
  --no-default-features --features esp32c5,band-2g

# Or USB + BLE KISS
cargo build --release --target riscv32imac-unknown-none-elf \
  --no-default-features --features esp32c5,band-2g,ble-kiss

espflash flash --port /dev/ttyACM1 target/riscv32imac-unknown-none-elf/release/esp-pdu-firmware
```

### D. ESP32-S3 (Heltec WiFi Kit 32 V3.1) — 2.4 GHz

```bash
source ~/export-esp.sh
cargo +esp build --release --target xtensa-esp32s3-none-elf \
  --no-default-features --features esp32s3,band-2g
espflash flash --port /dev/ttyUSB0 target/xtensa-esp32s3-none-elf/release/esp-pdu-firmware
```

### E. ESP32 (ESP-WROOM-32) — 2.4 GHz

```bash
source ~/export-esp.sh
cargo +esp build --release --target xtensa-esp32-none-elf \
  --no-default-features --features esp32,band-2g
espflash flash --port /dev/ttyACM0 target/xtensa-esp32-none-elf/release/esp-pdu-firmware
```

---

## 5. Amateur Radio Band Plans & RF Notes

> [!WARNING]
> **Do NOT widen `AMATEUR_5GHZ_CHANNELS` or `MIN/MAX_AMATEUR_CHANNEL` without verifying local law, bandplans, and hardware limits:**
> - **DFS & primary radar interference:** 5 GHz channels `132, 136, 140` (`5650–5710 MHz`) sit immediately above primary C-band weather radars (`5600–5650 MHz`) and share spectrum with primary radiolocation (`5650–5725 MHz`). **The ESP32-C5 does not implement active DFS radar detection (CAC / In-Service Monitoring).**
> - **IARU Region 1 satellite & narrowband sub-bands:** `5650–5670 MHz` is allocated to amateur-satellite uplinks and `5668 MHz` is the narrowband CW/SSB calling frequency — wideband Wi-Fi transmissions on `132`/`136` cause harmful interference there.
> - **Regulatory boundary violations:** Channel `144` (`5710–5730 MHz`) straddles the `5725 MHz` ETSI/FR boundary; channel `169` (`5845 MHz`) spills to `5855 MHz` outside the `5650–5850 MHz` allocation; 2.4 GHz channel `7+` spills above `2450 MHz`.
> - **Operator responsibility:** Before widening channels or changing `CountryInfo::from(*b"FR")`, verify your national amateur license terms, IARU bandplan, EIRP limits, and antenna VSWR.
>
> **Antenna Safety:** Attach a **dual-band or 5 GHz antenna** before transmitting with `band-5g` builds. Standard 2.4 GHz antennas present high VSWR at 5.6–5.8 GHz.

| Band Feature | Amateur Allocation | Allowed Wi-Fi Channels | Default Channel | Default PHY Rate | Allowed PHY Rates |
|--------------|--------------------|------------------------|-----------------|------------------|-------------------|
| `band-2g` | 2400–2450 MHz (FR) | `1..=6` (2412–2437 MHz) | `1` (2412 MHz) | `1m` (802.11b) | `1m..54m`, `mcs0..mcs7`, `lr-512k`, `lr-250k` |
| `band-5g` | 5650–5850 MHz (6 cm, all IARU regions non-DFS subset) | `149, 153, 157, 161, 165` (5745–5825 MHz, occupied 5735–5835 MHz) | `149` (5745 MHz) | `6m` (802.11a) | `6m..54m`, `mcs0..mcs7` |

- **Regulatory domain:** Firmware explicitly sets `CountryInfo::from(*b"FR")` (France / ETSI / IARU Region 1) instead of relying on `esp-radio`'s `"CN"` default. Note that Espressif's `FR` (`ESP_WIFI_REGULATORY_TYPE_CE`) regulatory blob allows `ch 1..=13` (2.4 GHz) and non-DFS `ch 149..=173` (5 GHz, with an internal SRD EIRP cap of ~13–14 dBm inside the Wi-Fi binary blob even when KISS reports `20.00 dBm`).
- Encryption is disabled (`encrypt: false`) for amateur radio compliance; callsign identification is the responsibility of upper-layer PDUs or `esp-pdu-tnc --callsign`.
- Default TX power is `20.0 dBm` (`80` in 0.25 dBm steps), adjustable via KISS `SetTxPowerQdbm (0x03)` (`8..=80`, i.e., `2.0..=20.0 dBm`).
- Panics reset the chip silently via `esp_hal::system::software_reset()` so text never corrupts the binary KISS stream.
- **Hardware workaround (`esp-hal 1.2.3`):** On `esp32c5`, `Wdt::set_timeout` / `set_wdt_enabled` omit setting `wdt_conf_update_en`, which otherwise leaves the bootloader's ~550 ms flashboot watchdog active. `src/main.rs` latches `wdt_conf_update_en` explicitly (fixed upstream in `esp-hal 1.3.0`).

---

## 6. Concurrent BLE KISS (`--features ble-kiss`)

When enabled, the firmware exposes **both** standard BLE KISS GATT services simultaneously and fans out every `Status` and RX `DataFrame` to USB/UART and any subscribed BLE TX characteristic. Both USB and BLE have full symmetric KISS and `SetHardware` control.

- **Advertising:** Shortened local name `ESP-PDU` + NUS UUID in scan response, Mobilinkd UUID in primary adv data; GAP device name is `ESP-PDU-XXXX` (`XXXX` = last 2 bytes of BT MAC).
- **Mobilinkd BLE KISS Service** (`00000001-ba2a-46c9-ae49-01b0961f68bb`):
  - RX (Write / Write Without Response): `00000002-ba2a-46c9-ae49-01b0961f68bb`
  - TX (Notify, chunked to `att_mtu - 3`): `00000003-ba2a-46c9-ae49-01b0961f68bb`
- **Nordic UART Service / NUS** (`6e400001-b5a3-f393-e0a9-e50e24dcca9e`):
  - RX (Write / Write Without Response): `6e400002-b5a3-f393-e0a9-e50e24dcca9e`
  - TX (Notify, chunked to `att_mtu - 3`): `6e400003-b5a3-f393-e0a9-e50e24dcca9e`
- **Headless USB safety:** On `esp32c5`, USB Serial/JTAG writes time out after 50 ms so running on battery/BLE without an open `/dev/ttyACM*` never blocks ESP-NOW RX or BLE KISS.
- **Security note:** For compatibility with Mobilinkd/APRS apps, `ble-kiss` defaults to unencrypted connections (with `SetUartBaud` always ignored over BLE so wireless clients cannot disrupt a host UART link). Add `,ble-encrypted` (e.g. `--features esp32c5,band-5g,ble-encrypted`) to request non-bonded Just Works LESC encryption, reject unencrypted GATT RX and TX CCCD writes with `INSUFFICIENT_ENCRYPTION`, and withhold TX notifications until the link is encrypted. (Because the board has no display/keyboard and `HostResources` keeps no persistent flash bond store, Just Works protects against passive eavesdropping only — not MITM — and avoids stale-bond lockouts after reboot.)

---

## 7. Testing Your Flashed ESP32

Use the stdlib-only hardware test helper [`../scripts/test-esp-tnc.py`](../scripts/test-esp-tnc.py):

```bash
# Read status from a single board
python3 ../scripts/test-esp-tnc.py status --port /dev/ttyACM1

# 2.4 GHz broadcast matrix across 2+ boards (ch 1 1m and ch 6 6m + OOB 5 GHz rejection)
python3 ../scripts/test-esp-tnc.py ping-2g --ports /dev/ttyACM0 /dev/ttyUSB0 /dev/ttyACM1 /dev/ttyACM2

# 5.6 GHz sweep across 5 legal non-DFS channels (149..=165) + mcs0 + OOB rejection
python3 ../scripts/test-esp-tnc.py sweep-5g --ports /dev/ttyACM1 /dev/ttyACM2

# End-to-end host gateway test (spawns esp-pdu-tnc, checks TCP KISS + CAT)
python3 ../scripts/test-esp-tnc.py tnc-test --ports /dev/ttyACM0 /dev/ttyUSB0 --freq 2412000000
python3 ../scripts/test-esp-tnc.py tnc-test --ports /dev/ttyACM1 /dev/ttyACM2 --freq 5745000000
```
