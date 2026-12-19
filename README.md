# Software Defined Radio (SDR) - Protocol Data Unit (PDU) Tools

A collection of utilities for sending and receiving data frames with SDRs like the PlutoSDR, HackRF, or MMDVM hat, and ESP32 / ESP32-S3 / ESP32-C5 ESP-NOW transceivers.

> **Prebuilt binaries & online ESP flasher:** Download releases or flash your ESP32 / ESP32-S3 / ESP32-C5 directly from your browser at **[https://w.fejoz.net/sdr-pdu/](https://w.fejoz.net/sdr-pdu/)**.

## Why PDU?

In satellite operations, you need a simple, reliable way to handle frames. I use the term **PDU** (Protocol Data Unit) instead of "packet" or "frame" to avoid confusion with traditional AX.25 packet radio. Here, a PDU is just the raw data you want to transmit - whether that is AX.25 or something custom.

## The Tools

- [**`hackrf-pdu-tx`**](./hackrf-pdu-tx/): An async 2-FSK transmitter for the HackRF One. It connects KISS-based digital protocols to the hardware and includes a CAT server for frequency control.
- [**`pluto-pdu-tx`**](./pluto-pdu-tx/): A gateway for the PlutoSDR (AD9361/AD9363) written in Rust. It supports KISS, CAT (for Doppler correction), and uses ARM NEON for faster DSP.
- [**`esp-pdu-firmware`**](./esp-pdu-firmware/): Embassy + `esp-radio` firmware for **ESP32**, **ESP32-S3**, and **ESP32-C5** providing unencrypted ESP-NOW KISS operation on 2.4 GHz (ch `1–6`) and 5.6 GHz non-DFS (ch `149–165`, France `FR` default), with concurrent **Bluetooth LE KISS** compatibility (including **Mobilinkd** and Nordic UART Service / NUS) on ESP32-C5 `ble-kiss` builds. Flash directly from your browser at [w.fejoz.net/sdr-pdu](https://w.fejoz.net/sdr-pdu/).
- [**`esp-pdu-tnc`**](./esp-pdu-tnc/): A host TCP/WebSocket KISS + CAT server bridging to `esp-pdu-firmware` TNCs over USB serial on 2.4 GHz and 5.6 GHz.
- [**`pdu-proxy`**](./pdu-proxy/): A developer tool that proxies a TCP KISS stream (like from Direwolf) to multiple TCP and WebSocket clients.
- [**`sdr-pdu-utils`**](./sdr-pdu-utils/): A shared Rust crate containing the core KISS and server logic used by the other tools.
- [**`js-client`**](./js-client/): A JavaScript library designed to talk to these tools over WebSockets.

## License

MIT or Apache 2.0.
