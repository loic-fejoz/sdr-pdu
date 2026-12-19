# esp-pdu-tnc & esp-pdu-firmware

A KISS + CAT (rigctld) gateway and ESP32 / ESP32-S3 / ESP32-C5 firmware for transmitting and receiving Protocol Data Units (PDUs) over **unencrypted ESP-NOW** in the **French 2.4 GHz amateur radio band (2400–2450 MHz, Wi-Fi channels 1–6)** and the **universal non-DFS 6 cm / 5.6 GHz amateur radio subset (5735–5835 MHz occupied, Wi-Fi channels 149–165 on ESP32-C5)**.

> [!WARNING]
> **Channel & Regulatory Domain Warning:** Firmware defaults explicitly to **France (`CountryInfo::from(*b"FR")`)** and restricts `band-5g` to `[149, 153, 157, 161, 165]` (non-DFS across all IARU regions). Do **not** re-enable `132..=144` (DFS / weather radar adjacency / Region 1 satellite & narrowband segment / ch `144` crossing `5725 MHz`; ESP32-C5 lacks active DFS radar detection) or `169` (spills past `5850 MHz`), or widen `band-2g` past ch `6` (spills past `2450 MHz`), without verifying local amateur license terms, bandplans, EIRP limits, and antenna VSWR.

## Architecture

- **`esp-pdu-protocol`**: Shared `#![no_std]` crate defining KISS framing, `SetHardware (0x06)` subcommands (channel, frequency, TX power, PHY rate, status), and amateur band channel validation:
  - 2.4 GHz (`band-2g`): channels `1..=6` (`2412..=2437 MHz`)
  - 5.6 GHz (`band-5g`, ESP32-C5 only): non-DFS channels `149, 153, 157, 161, 165` (`5745..=5825 MHz`)
- **`esp-pdu-firmware`**: Embassy (`esp-rtos`) + `esp-hal 1.2.3` + `esp-radio 1.0.0-beta.1` (ESP-NOW + optional `trouble-host` BLE 5.0 KISS) firmware with composable Cargo features:
  - Chip (pick one): `esp32` (UART0 GPIO1/GPIO3), `esp32s3` (UART0 GPIO43/GPIO44), `esp32c5` (built-in USB Serial/JTAG)
  - Band (pick one, compile-time RF lock): `band-2g` or `band-5g` (`band-5g` requires `esp32c5`)
  - Optional: `ble-kiss` (concurrent BLE GATT server exposing both Mobilinkd BLE KISS and Nordic UART Service, symmetric with USB/UART KISS and `SetHardware`), `ble-encrypted` (adds non-bonded Just Works LESC encryption and guards RX/CCCD/TX)
- **`esp-pdu-tnc`**: Host Tokio service exposing bidirectional TCP KISS (`--kiss-port`), WebSocket KISS (`--kiss-ws-port`), and CAT (`--cat-port`) servers over the ESP32 USB serial port (auto-defaults `--phy-rate` to `1m` on 2.4 GHz and `6m` on 5.6 GHz).

See [OVER_THE_AIR.md](./OVER_THE_AIR.md) for the full RF, PHY modulation, preamble, and ESP-NOW MPDU specification (for building an independent SDR decoder).

## Toolchain Setup (First Time)

Run the non-root installer/updater script (installs/checks `riscv32imac-unknown-none-elf`, Xtensa `esp` toolchain >= 1.95.0, and `espflash 4.7.0`):

```bash
./scripts/install-esp-toolchain.sh
source ~/export-esp.sh
```

## Building & Flashing Firmware

### ESP32-C5 — 5.6 GHz + Concurrent BLE KISS (e.g. `/dev/ttyACM1`, `/dev/ttyACM2`)

```bash
cd esp-pdu-firmware
cargo build --release --target riscv32imac-unknown-none-elf --no-default-features --features esp32c5,band-5g,ble-kiss
espflash flash --port /dev/ttyACM1 target/riscv32imac-unknown-none-elf/release/esp-pdu-firmware
```

*(Other ESP32-C5 variants: `--features esp32c5,band-5g`, `--features esp32c5,band-2g,ble-kiss`, or `--features esp32c5,band-2g`.)*

### Heltec WiFi Kit 32 V3.1 (ESP32-S3, e.g. `/dev/ttyUSB0`)

```bash
source ~/export-esp.sh
cd esp-pdu-firmware
cargo +esp build --release --target xtensa-esp32s3-none-elf --features esp32s3,band-2g --no-default-features
espflash flash --port /dev/ttyUSB0 target/xtensa-esp32s3-none-elf/release/esp-pdu-firmware
```

### ESP-WROOM-32 (ESP32, e.g. `/dev/ttyACM0`)

```bash
source ~/export-esp.sh
cd esp-pdu-firmware
cargo +esp build --release --target xtensa-esp32-none-elf --features esp32,band-2g --no-default-features
espflash flash --port /dev/ttyACM0 target/xtensa-esp32-none-elf/release/esp-pdu-firmware
```

## BLE KISS Connectivity (`--features ble-kiss`)

When built with `ble-kiss`, the firmware advertises as `ESP-PDU` (GAP device name `ESP-PDU-XXXX`, where `XXXX` are the last 2 bytes of the Bluetooth MAC) and exposes **both** standard BLE KISS GATT profiles concurrently with USB/UART serial:

- **Mobilinkd BLE KISS Service:** `00000001-ba2a-46c9-ae49-01b0961f68bb`
  - RX (Write / Write Without Response): `00000002-ba2a-46c9-ae49-01b0961f68bb`
  - TX (Notify): `00000003-ba2a-46c9-ae49-01b0961f68bb`
- **Nordic UART Service (NUS):** `6e400001-b5a3-f393-e0a9-e50e24dcca9e`
  - RX (Write / Write Without Response): `6e400002-b5a3-f393-e0a9-e50e24dcca9e`
  - TX (Notify): `6e400003-b5a3-f393-e0a9-e50e24dcca9e`

Both USB and BLE have full symmetric KISS and `SetHardware` control; received ESP-NOW `Status` + `DataFrame` packets are fanned out to both transports.

## Features & Operations

- **Dynamic Baud Rate Negotiation (`--baud-rate`):** UART-based firmware (ESP32, ESP32-S3) boots at `115200` baud; `esp-pdu-tnc` automatically negotiates higher rates (e.g. `--baud-rate 921600`) via `SetUartBaud`. On ESP32-C5 (native USB Serial/JTAG), `SetUartBaud` is accepted as a harmless no-op.
- **Automatic Serial Reconnect & Reboot Recovery:** TCP/WS KISS and CAT servers stay alive across USB disconnects or ESP32 watchdog/panic resets, automatically reconnecting and re-applying active radio configuration.
- **Fail-Safe Callsign ID Beacon (`--callsign`, `--beacon-interval-secs`):** Optionally transmits `DE <CALLSIGN> ESP-PDU-TNC` periodically whenever TX activity occurred during the interval (default `600` seconds).
- **CAT Signal Strength:** Supports `l STRENGTH` (S9-normalized `rssi_dbm + 73`) and `l RAWSTR` (raw `rssi_dbm`) over Hamlib `rigctld`.

## Running the Host KISS + CAT Servers

Terminal 1 (ESP-WROOM-32, 2.4 GHz):

```bash
cargo run --release -p esp-pdu-tnc -- --serial-port /dev/ttyACM0 --kiss-port 8001 --kiss-ws-port 8002 --cat-port 4532 -f 2412000000
```

Terminal 2 (Heltec V3.1, 2.4 GHz):

```bash
cargo run --release -p esp-pdu-tnc -- --serial-port /dev/ttyUSB0 --kiss-port 8011 --kiss-ws-port 8012 --cat-port 4542 -f 2412000000
```

Terminal 3 (ESP32-C5, 5.6 GHz, defaults to `6m` OFDM on ch 149):

```bash
cargo run --release -p esp-pdu-tnc -- --serial-port /dev/ttyACM1 --kiss-port 8021 --kiss-ws-port 8022 --cat-port 4552 -f 5745000000
```

## Hardware Testing

See [`../esp-pdu-firmware/README.md`](../esp-pdu-firmware/README.md) for all firmware build/flash variants and [`../scripts/test-esp-tnc.py`](../scripts/test-esp-tnc.py) for quick status, 2.4 GHz interop matrix, 5.6 GHz channel sweep, and end-to-end `esp-pdu-tnc` TCP KISS + CAT checks.
