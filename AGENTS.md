# Software Defined Radio (SDR) - Protocol Data Unit (PDU)

## Mission

Develop a set of utility tools to use SDR radios like plutosdr, hackrf, or MMDVM Hat to send and receive frames in various modes for hamradio operations, like satellites QSO.

## Project Map

- `hackrf-pdu-tx`: a KISS and CAT server to send 2FSK frames over an HackRF
- `pluto-pdu-tx`: a KISS and CAT server to send 2FSK frames over a PlutoSDR
- `esp-pdu-tnc`: a host TCP/WS KISS and CAT server bridging to ESP32/ESP32-S3/ESP32-C5 ESP-NOW TNCs (2.4 GHz and 5.6 GHz)
- `esp-pdu-firmware`: Embassy (`esp-rtos`) + `esp-hal` + `esp-radio` firmware for ESP32, ESP32-S3, and ESP32-C5 (`band-2g`, `band-5g`, optional concurrent `ble-kiss`)
- `esp-pdu-protocol`: shared `#![no_std]` KISS and `SetHardware` protocol definitions
- `pdu-proxy`: a TCP/WS KISS proxy for TCP KISS.
- `sdr-pdu-utils`: a Rust crate for shared code

You must read individual `AGENTS.md` files to follow their own guidelines.

## Tech Stack

- **Language:** Rust (Nightly Edition 2024)

## Documentation & Conventions

Refer to the following global documentation before any work:
- **[Global Conventions](agent_docs/conventions.md)**: Mandatory standards for code, async patterns, and documentation.

## Development Principles

- **Context Preservation:** NEVER remove technical comments explaining hardware workarounds, SIMD logic, or critical timing.
- **Documentation Integrity:** When updating `README.md` or `agent_docs`, ensure that existing technical context, "human-centric" instructions (e.g., cross-compilation examples), and feature descriptions are preserved or refined. Never delete useful documentation to "clean up" unless it is factually incorrect.

## Regulatory & Country Defaults

- **Default country:** **France (`FR` / ANFR-ARCEP / IARU Region 1)**.
- **Never rely on library/vendor regulatory defaults:** Frameworks like `esp-radio` default to `"CN"` if unconfigured. Always set the French regulatory domain explicitly (e.g., `CountryInfo::from(*b"FR")`) and verify allowed channels and TX power limits against the actual radio/regulatory table.
- **Approved amateur Wi-Fi channel subsets:**
  - `band-2g` (2400–2450 MHz): channels `1..=6` (`2412–2437 MHz`, 22 MHz BW strictly inside 2400–2450 MHz).
  - `band-5g` (5650–5850 MHz, 6 cm): narrowed to `[149, 153, 157, 161, 165]` (`5745–5825 MHz`, occupied `5735–5835 MHz`) — the universal non-DFS subset valid across all three IARU regions. Do **not** re-enable `132..=144` (DFS / C-band weather radar adjacency / Region 1 satellite & narrowband segment / ch `144` crossing the 5725 MHz ETSI boundary) or `169` (spills past 5850 MHz) without explicit user approval and regulatory/hardware verification.

## Verification Mandate
A task is only complete when:
1. `cargo test --workspace` passes.
2. `cargo clippy --workspace --all-targets -- -D warnings` passes.
3. Code is formatted with `cargo fmt`.
