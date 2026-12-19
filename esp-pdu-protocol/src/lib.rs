#![no_std]

/// KISS framing bytes (AX.25 / TNC KISS specification)
pub const FEND: u8 = 0xC0;
pub const FESC: u8 = 0xDB;
pub const TFEND: u8 = 0xDC;
pub const TFESC: u8 = 0xDD;

/// Maximum ESP-NOW payload size in bytes (no fragmentation in firmware).
pub const MAX_ESPNOW_PDU_LEN: usize = 250;

/// Maximum decoded KISS frame size (1 command byte + 250 PDU bytes, with headroom).
pub const MAX_KISS_FRAME_LEN: usize = 256;

/// Amateur radio Wi-Fi band selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioBand {
    Band2G,
    Band5G,
}

/// French 2.4 GHz Amateur Radio band limits (2400 - 2450 MHz).
/// Wi-Fi channels 1..=6 (center 2412..=2437 MHz, 22 MHz BW -> 2401..=2448 MHz)
/// stay strictly within 2400..=2450 MHz.
pub const AMATEUR_24GHZ_MIN_HZ: u64 = 2_400_000_000;
pub const AMATEUR_24GHZ_MAX_HZ: u64 = 2_450_000_000;
pub const MIN_AMATEUR_CHANNEL: u8 = 1;
pub const MAX_AMATEUR_CHANNEL: u8 = 6;
pub const DEFAULT_2G_CHANNEL: u8 = 1;

/// French 6 cm (5.6 GHz) Amateur Radio band limits (5650 - 5850 MHz, ANFR / IARU Region 1).
///
/// The selectable channel list is intentionally narrowed to the universal non-DFS subset
/// `[149, 153, 157, 161, 165]` (centers 5745..=5825 MHz, occupied 5735..=5835 MHz), which sits
/// strictly inside the 6 cm amateur allocation across all three IARU regions and avoids:
/// - Channels 132..=140: DFS channels adjacent to primary C-band weather radar (5600-5650 MHz)
///   and overlapping Region 1 satellite uplink / narrowband segments (5650-5680 MHz); ESP32-C5
///   does not implement active DFS radar detection (CAC / In-Service Monitoring).
/// - Channel 144 (5710-5730 MHz): DFS channel that also straddles the 5725 MHz ETSI/FR boundary.
/// - Channel 169 (5845 MHz): spills to 5855 MHz, outside the 5650-5850 MHz amateur allocation.
pub const AMATEUR_5GHZ_MIN_HZ: u64 = 5_650_000_000;
pub const AMATEUR_5GHZ_MAX_HZ: u64 = 5_850_000_000;
pub const AMATEUR_5GHZ_MIN_SELECTABLE_HZ: u64 = 5_735_000_000;
pub const AMATEUR_5GHZ_MAX_SELECTABLE_HZ: u64 = 5_835_000_000;
pub const AMATEUR_5GHZ_CHANNELS: [u8; 5] = [149, 153, 157, 161, 165];
pub const DEFAULT_5G_CHANNEL: u8 = 149;

/// Minimum and maximum ESP32 Wi-Fi TX power in quarter-dBm units (2.0 dBm ..= 20.0 dBm).
pub const MIN_TX_POWER_QDBM: u8 = 8;
pub const MAX_TX_POWER_QDBM: u8 = 80;

/// Check whether a UART baud rate is supported for dynamic host-TNC negotiation.
pub const fn is_valid_uart_baud(baud: u32) -> bool {
    matches!(
        baud,
        9_600 | 19_200 | 38_400 | 57_600 | 115_200 | 230_400 | 460_800 | 921_600
    )
}

/// KISS command codes (lower nibble of the KISS type byte).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum KissCommand {
    DataFrame = 0x00,
    TxDelay = 0x01,
    Persistence = 0x02,
    SlotTime = 0x03,
    TxTail = 0x04,
    FullDuplex = 0x05,
    SetHardware = 0x06,
    Return = 0x0F,
}

impl KissCommand {
    /// Decode a KISS type byte (`port 0` commands `0x00..=0x06`, or `0xFF` for `Return`).
    /// Non-zero KISS ports and `0x0F` (unless `0xFF`) are rejected.
    pub fn from_type_byte(byte: u8) -> Option<Self> {
        if byte == 0xFF {
            return Some(Self::Return);
        }
        if (byte & 0xF0) != 0 {
            return None;
        }
        match byte & 0x0F {
            0x00 => Some(Self::DataFrame),
            0x01 => Some(Self::TxDelay),
            0x02 => Some(Self::Persistence),
            0x03 => Some(Self::SlotTime),
            0x04 => Some(Self::TxTail),
            0x05 => Some(Self::FullDuplex),
            0x06 => Some(Self::SetHardware),
            _ => None,
        }
    }

    /// Alias for [`KissCommand::from_type_byte`].
    pub fn from_nibble(byte: u8) -> Option<Self> {
        Self::from_type_byte(byte)
    }
}

/// Supported ESP-NOW PHY data rates and modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PhyRate {
    Rate1ML = 0x00,
    Rate2ML = 0x01,
    Rate5_5ML = 0x02,
    Rate11ML = 0x03,
    Rate6M = 0x04,
    Rate9M = 0x05,
    Rate12M = 0x06,
    Rate18M = 0x07,
    Rate24M = 0x08,
    Rate36M = 0x09,
    Rate48M = 0x0A,
    Rate54M = 0x0B,
    RateMcs0Lgi = 0x10,
    RateMcs1Lgi = 0x11,
    RateMcs2Lgi = 0x12,
    RateMcs3Lgi = 0x13,
    RateMcs4Lgi = 0x14,
    RateMcs5Lgi = 0x15,
    RateMcs6Lgi = 0x16,
    RateMcs7Lgi = 0x17,
    RateLr512K = 0x20,
    RateLr250K = 0x21,
}

impl PhyRate {
    pub fn from_u8(val: u8) -> Option<Self> {
        match val {
            0x00 => Some(Self::Rate1ML),
            0x01 => Some(Self::Rate2ML),
            0x02 => Some(Self::Rate5_5ML),
            0x03 => Some(Self::Rate11ML),
            0x04 => Some(Self::Rate6M),
            0x05 => Some(Self::Rate9M),
            0x06 => Some(Self::Rate12M),
            0x07 => Some(Self::Rate18M),
            0x08 => Some(Self::Rate24M),
            0x09 => Some(Self::Rate36M),
            0x0A => Some(Self::Rate48M),
            0x0B => Some(Self::Rate54M),
            0x10 => Some(Self::RateMcs0Lgi),
            0x11 => Some(Self::RateMcs1Lgi),
            0x12 => Some(Self::RateMcs2Lgi),
            0x13 => Some(Self::RateMcs3Lgi),
            0x14 => Some(Self::RateMcs4Lgi),
            0x15 => Some(Self::RateMcs5Lgi),
            0x16 => Some(Self::RateMcs6Lgi),
            0x17 => Some(Self::RateMcs7Lgi),
            0x20 => Some(Self::RateLr512K),
            0x21 => Some(Self::RateLr250K),
            _ => None,
        }
    }

    pub fn is_long_range(self) -> bool {
        matches!(self, Self::RateLr512K | Self::RateLr250K)
    }

    /// Returns true if this PHY rate is valid for the given radio band.
    /// 802.11b DSSS/CCK and Espressif 802.11LR are 2.4 GHz only.
    pub const fn is_valid_for_band(self, band: RadioBand) -> bool {
        match band {
            RadioBand::Band2G => true,
            RadioBand::Band5G => matches!(
                self,
                Self::Rate6M
                    | Self::Rate9M
                    | Self::Rate12M
                    | Self::Rate18M
                    | Self::Rate24M
                    | Self::Rate36M
                    | Self::Rate48M
                    | Self::Rate54M
                    | Self::RateMcs0Lgi
                    | Self::RateMcs1Lgi
                    | Self::RateMcs2Lgi
                    | Self::RateMcs3Lgi
                    | Self::RateMcs4Lgi
                    | Self::RateMcs5Lgi
                    | Self::RateMcs6Lgi
                    | Self::RateMcs7Lgi
            ),
        }
    }

    /// Default PHY rate for the given radio band (`1m` on 2.4 GHz, `6m` on 5.6 GHz).
    pub const fn default_for_band(band: RadioBand) -> Self {
        match band {
            RadioBand::Band2G => Self::Rate1ML,
            RadioBand::Band5G => Self::Rate6M,
        }
    }
}

/// Subcommands carried inside KISS `SetHardware (0x06)` frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardwareCommand {
    /// Set Wi-Fi channel (1..=6 for 2.4 GHz, or 149/153/157/161/165 non-DFS for 5.6 GHz).
    SetChannel(u8),
    /// Set frequency in Hz (mapped to nearest legal amateur channel in 2.4 GHz or 5.6 GHz).
    SetFrequencyHz(u64),
    /// Set TX power in quarter-dBm units (8..=80 => 2.0..=20.0 dBm).
    SetTxPowerQdbm(u8),
    /// Set ESP-NOW PHY data rate and mode.
    SetPhyRate(PhyRate),
    /// Set TX destination peer MAC (`FF:FF:FF:FF:FF:FF` for broadcast, or unicast peer MAC).
    SetPeerMac([u8; 6]),
    /// Query current TX destination peer MAC.
    GetPeerMac,
    /// Peer MAC response from firmware.
    PeerMac([u8; 6]),
    /// Set UART0 baud rate dynamically (host <-> firmware negotiation).
    SetUartBaud(u32),
    /// Query current firmware radio status.
    GetStatus,
    /// Status response from firmware.
    Status {
        channel: u8,
        tx_power_qdbm: u8,
        phy_rate: PhyRate,
        rx_count: u32,
        tx_count: u32,
        last_rssi: i8,
        last_src_mac: [u8; 6],
    },
}

impl HardwareCommand {
    pub const SUB_SET_CHANNEL: u8 = 0x01;
    pub const SUB_SET_FREQ_HZ: u8 = 0x02;
    pub const SUB_SET_TX_POWER: u8 = 0x03;
    pub const SUB_SET_PHY_RATE: u8 = 0x04;
    pub const SUB_GET_STATUS: u8 = 0x05;
    pub const SUB_SET_PEER_MAC: u8 = 0x07;
    pub const SUB_GET_PEER_MAC: u8 = 0x08;
    pub const SUB_SET_UART_BAUD: u8 = 0x09;
    pub const SUB_STATUS_RESP: u8 = 0x85;
    pub const SUB_PEER_MAC_RESP: u8 = 0x88;

    /// Encode this hardware command (without the leading KISS `0x06` byte) into `out`.
    /// Returns the number of bytes written.
    pub fn encode(&self, out: &mut [u8]) -> Option<usize> {
        match *self {
            Self::SetChannel(ch) => {
                if out.len() < 2 {
                    return None;
                }
                out[0] = Self::SUB_SET_CHANNEL;
                out[1] = ch;
                Some(2)
            }
            Self::SetFrequencyHz(hz) => {
                if out.len() < 9 {
                    return None;
                }
                out[0] = Self::SUB_SET_FREQ_HZ;
                out[1..9].copy_from_slice(&hz.to_be_bytes());
                Some(9)
            }
            Self::SetTxPowerQdbm(qdbm) => {
                if out.len() < 2 {
                    return None;
                }
                out[0] = Self::SUB_SET_TX_POWER;
                out[1] = qdbm;
                Some(2)
            }
            Self::SetPhyRate(rate) => {
                if out.len() < 2 {
                    return None;
                }
                out[0] = Self::SUB_SET_PHY_RATE;
                out[1] = rate as u8;
                Some(2)
            }
            Self::SetPeerMac(mac) => {
                if out.len() < 7 {
                    return None;
                }
                out[0] = Self::SUB_SET_PEER_MAC;
                out[1..7].copy_from_slice(&mac);
                Some(7)
            }
            Self::GetPeerMac => {
                if out.is_empty() {
                    return None;
                }
                out[0] = Self::SUB_GET_PEER_MAC;
                Some(1)
            }
            Self::PeerMac(mac) => {
                if out.len() < 7 {
                    return None;
                }
                out[0] = Self::SUB_PEER_MAC_RESP;
                out[1..7].copy_from_slice(&mac);
                Some(7)
            }
            Self::SetUartBaud(baud) => {
                if out.len() < 5 {
                    return None;
                }
                out[0] = Self::SUB_SET_UART_BAUD;
                out[1..5].copy_from_slice(&baud.to_be_bytes());
                Some(5)
            }
            Self::GetStatus => {
                if out.is_empty() {
                    return None;
                }
                out[0] = Self::SUB_GET_STATUS;
                Some(1)
            }
            Self::Status {
                channel,
                tx_power_qdbm,
                phy_rate,
                rx_count,
                tx_count,
                last_rssi,
                last_src_mac,
            } => {
                if out.len() < 19 {
                    return None;
                }
                out[0] = Self::SUB_STATUS_RESP;
                out[1] = channel;
                out[2] = tx_power_qdbm;
                out[3] = phy_rate as u8;
                out[4..8].copy_from_slice(&rx_count.to_be_bytes());
                out[8..12].copy_from_slice(&tx_count.to_be_bytes());
                out[12] = last_rssi as u8;
                out[13..19].copy_from_slice(&last_src_mac);
                Some(19)
            }
        }
    }

    /// Decode a hardware command from the payload following the KISS `0x06` byte.
    pub fn decode(payload: &[u8]) -> Option<Self> {
        let &sub = payload.first()?;
        match sub {
            Self::SUB_SET_CHANNEL if payload.len() >= 2 => Some(Self::SetChannel(payload[1])),
            Self::SUB_SET_FREQ_HZ if payload.len() >= 9 => {
                let mut bytes = [0u8; 8];
                bytes.copy_from_slice(&payload[1..9]);
                Some(Self::SetFrequencyHz(u64::from_be_bytes(bytes)))
            }
            Self::SUB_SET_TX_POWER if payload.len() >= 2 => Some(Self::SetTxPowerQdbm(payload[1])),
            Self::SUB_SET_PHY_RATE if payload.len() >= 2 => {
                PhyRate::from_u8(payload[1]).map(Self::SetPhyRate)
            }
            Self::SUB_SET_PEER_MAC if payload.len() >= 7 => {
                let mut mac = [0u8; 6];
                mac.copy_from_slice(&payload[1..7]);
                Some(Self::SetPeerMac(mac))
            }
            Self::SUB_GET_PEER_MAC => Some(Self::GetPeerMac),
            Self::SUB_PEER_MAC_RESP if payload.len() >= 7 => {
                let mut mac = [0u8; 6];
                mac.copy_from_slice(&payload[1..7]);
                Some(Self::PeerMac(mac))
            }
            Self::SUB_SET_UART_BAUD if payload.len() >= 5 => {
                Some(Self::SetUartBaud(u32::from_be_bytes([
                    payload[1], payload[2], payload[3], payload[4],
                ])))
            }
            Self::SUB_GET_STATUS => Some(Self::GetStatus),
            Self::SUB_STATUS_RESP if payload.len() >= 13 => {
                let channel = payload[1];
                let tx_power_qdbm = payload[2];
                let phy_rate = PhyRate::from_u8(payload[3])?;
                let rx_count = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]);
                let tx_count =
                    u32::from_be_bytes([payload[8], payload[9], payload[10], payload[11]]);
                let last_rssi = payload[12] as i8;
                let mut last_src_mac = [0u8; 6];
                if payload.len() >= 19 {
                    last_src_mac.copy_from_slice(&payload[13..19]);
                }
                Some(Self::Status {
                    channel,
                    tx_power_qdbm,
                    phy_rate,
                    rx_count,
                    tx_count,
                    last_rssi,
                    last_src_mac,
                })
            }
            _ => None,
        }
    }
}

/// Returns true if `channel` is a legal French 2.4 GHz amateur Wi-Fi channel (1..=6).
pub const fn is_amateur_2g_channel(channel: u8) -> bool {
    channel >= MIN_AMATEUR_CHANNEL && channel <= MAX_AMATEUR_CHANNEL
}

/// Returns true if `channel` is a legal French 6 cm (5.6 GHz) amateur 20 MHz Wi-Fi channel.
pub const fn is_amateur_5g_channel(channel: u8) -> bool {
    let mut i = 0;
    while i < AMATEUR_5GHZ_CHANNELS.len() {
        if AMATEUR_5GHZ_CHANNELS[i] == channel {
            return true;
        }
        i += 1;
    }
    false
}

/// Return the amateur radio band corresponding to `channel`, if valid.
pub const fn channel_band(channel: u8) -> Option<RadioBand> {
    if is_amateur_2g_channel(channel) {
        Some(RadioBand::Band2G)
    } else if is_amateur_5g_channel(channel) {
        Some(RadioBand::Band5G)
    } else {
        None
    }
}

/// Convert a legal 2.4 GHz or 5.6 GHz Wi-Fi channel to its center frequency in Hz.
pub const fn channel_to_freq_hz(channel: u8) -> Option<u64> {
    if is_amateur_2g_channel(channel) {
        Some(2_407_000_000 + (channel as u64) * 5_000_000)
    } else if is_amateur_5g_channel(channel) {
        Some(5_000_000_000 + (channel as u64) * 5_000_000)
    } else {
        None
    }
}

/// Map a frequency in Hz to the nearest legal French 2.4 GHz amateur Wi-Fi channel (1..=6).
/// Returns `None` if the frequency is outside `2400..=2450 MHz` or `>= 2439.5 MHz` (where the
/// nearest 22 MHz Wi-Fi channel would be ch 7, spilling above 2450 MHz).
pub fn freq_hz_to_amateur_2g_channel(freq_hz: u64) -> Option<u8> {
    if !(AMATEUR_24GHZ_MIN_HZ..=AMATEUR_24GHZ_MAX_HZ).contains(&freq_hz) {
        return None;
    }
    // Channel 1 = 2412 MHz, Channel 6 = 2437 MHz.
    // Reject frequencies >= 2439.5 MHz (midpoint between ch 6 and ch 7, which spills > 2450 MHz).
    if freq_hz >= 2_439_500_000 {
        return None;
    }
    if freq_hz <= 2_412_000_000 {
        return Some(1);
    }
    let offset_mhz = (freq_hz - 2_407_000_000 + 2_500_000) / 5_000_000;
    let ch = offset_mhz as u8;
    if is_amateur_2g_channel(ch) {
        Some(ch)
    } else {
        None
    }
}

/// Map a frequency in Hz to the nearest legal non-DFS 6 cm (5.6 GHz) amateur Wi-Fi channel.
/// Returns `None` if outside `5735..=5835 MHz` (channels 149..=165 occupy `5735..=5835 MHz`;
/// lower frequencies map to excluded DFS channels 132..=144, and higher frequencies spill past
/// 5850 MHz or map to excluded channel 169).
pub fn freq_hz_to_amateur_5g_channel(freq_hz: u64) -> Option<u8> {
    if !(AMATEUR_5GHZ_MIN_SELECTABLE_HZ..=AMATEUR_5GHZ_MAX_SELECTABLE_HZ).contains(&freq_hz) {
        return None;
    }
    let mut best_ch = AMATEUR_5GHZ_CHANNELS[0];
    let mut best_dist = u64::MAX;
    for ch in AMATEUR_5GHZ_CHANNELS {
        if let Some(center) = channel_to_freq_hz(ch) {
            let dist = freq_hz.abs_diff(center);
            if dist < best_dist {
                best_dist = dist;
                best_ch = ch;
            }
        }
    }
    Some(best_ch)
}

/// Map a frequency in Hz to the nearest legal amateur Wi-Fi channel
/// in either the 2.4 GHz band (`1..=6`) or the non-DFS 5.6 GHz band (`149..=165`).
pub fn freq_hz_to_amateur_channel(freq_hz: u64) -> Option<u8> {
    freq_hz_to_amateur_2g_channel(freq_hz).or_else(|| freq_hz_to_amateur_5g_channel(freq_hz))
}

/// Encode a raw KISS frame (command byte + payload) with FEND/FESC escaping into `out`.
/// Returns `None` if `out` is too small.
pub fn encode_kiss_frame(frame: &[u8], out: &mut [u8]) -> Option<usize> {
    let mut pos = 0;
    if pos >= out.len() {
        return None;
    }
    out[pos] = FEND;
    pos += 1;

    for &b in frame {
        match b {
            FEND => {
                if pos + 2 > out.len() {
                    return None;
                }
                out[pos] = FESC;
                out[pos + 1] = TFEND;
                pos += 2;
            }
            FESC => {
                if pos + 2 > out.len() {
                    return None;
                }
                out[pos] = FESC;
                out[pos + 1] = TFESC;
                pos += 2;
            }
            other => {
                if pos + 1 > out.len() {
                    return None;
                }
                out[pos] = other;
                pos += 1;
            }
        }
    }

    if pos >= out.len() {
        return None;
    }
    out[pos] = FEND;
    pos += 1;
    Some(pos)
}

/// Incremental `no_std` KISS frame decoder for byte streams (e.g., UART).
pub struct KissStreamDecoder<const N: usize> {
    buf: [u8; N],
    len: usize,
    in_frame: bool,
    escaped: bool,
}

impl<const N: usize> Default for KissStreamDecoder<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> KissStreamDecoder<N> {
    pub const fn new() -> Self {
        Self {
            buf: [0u8; N],
            len: 0,
            in_frame: false,
            escaped: false,
        }
    }

    /// Feed a single byte into the decoder.
    /// Returns `Some(&[u8])` when a complete non-empty KISS frame is decoded.
    pub fn push_byte(&mut self, byte: u8) -> Option<&[u8]> {
        if byte == FEND {
            if self.in_frame && self.len > 0 {
                let frame_len = self.len;
                self.len = 0;
                self.escaped = false;
                // Keep in_frame = true because a single FEND can delimit consecutive frames.
                return Some(&self.buf[..frame_len]);
            }
            self.in_frame = true;
            self.len = 0;
            self.escaped = false;
            return None;
        }

        if !self.in_frame {
            return None;
        }

        let decoded_byte = if self.escaped {
            self.escaped = false;
            match byte {
                TFEND => FEND,
                TFESC => FESC,
                other => other,
            }
        } else if byte == FESC {
            self.escaped = true;
            return None;
        } else {
            byte
        };

        if self.len < N {
            self.buf[self.len] = decoded_byte;
            self.len += 1;
        } else {
            // Frame exceeded buffer capacity; drop and wait for next FEND.
            self.in_frame = false;
            self.len = 0;
            self.escaped = false;
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_amateur_channel_mapping() {
        assert_eq!(channel_to_freq_hz(1), Some(2_412_000_000));
        assert_eq!(channel_to_freq_hz(6), Some(2_437_000_000));
        assert_eq!(channel_to_freq_hz(0), None);
        assert_eq!(channel_to_freq_hz(7), None);
        assert_eq!(channel_band(1), Some(RadioBand::Band2G));
        assert_eq!(channel_band(6), Some(RadioBand::Band2G));

        assert_eq!(freq_hz_to_amateur_channel(2_400_000_000), Some(1));
        assert_eq!(freq_hz_to_amateur_channel(2_412_000_000), Some(1));
        assert_eq!(freq_hz_to_amateur_channel(2_414_500_000), Some(2));
        assert_eq!(freq_hz_to_amateur_channel(2_437_000_000), Some(6));
        assert_eq!(freq_hz_to_amateur_channel(2_439_499_999), Some(6));
        assert_eq!(freq_hz_to_amateur_channel(2_439_500_000), None); // Ch 7 boundary
        assert_eq!(freq_hz_to_amateur_channel(2_442_000_000), None); // Ch 7 spills > 2450 MHz
        assert_eq!(freq_hz_to_amateur_channel(144_000_000), None);

        // 5.6 GHz (6 cm) universal non-DFS amateur subset
        let expected_5g = [
            (149, 5_745_000_000),
            (153, 5_765_000_000),
            (157, 5_785_000_000),
            (161, 5_805_000_000),
            (165, 5_825_000_000),
        ];
        for (ch, hz) in expected_5g {
            assert!(is_amateur_5g_channel(ch));
            assert!(!is_amateur_2g_channel(ch));
            assert_eq!(channel_band(ch), Some(RadioBand::Band5G));
            assert_eq!(channel_to_freq_hz(ch), Some(hz));
            assert_eq!(freq_hz_to_amateur_5g_channel(hz), Some(ch));
            assert_eq!(freq_hz_to_amateur_channel(hz), Some(ch));
        }

        // Band edges and nearest mapping
        assert_eq!(freq_hz_to_amateur_5g_channel(5_735_000_000), Some(149));
        assert_eq!(freq_hz_to_amateur_5g_channel(5_755_000_000), Some(149));
        assert_eq!(freq_hz_to_amateur_5g_channel(5_756_000_000), Some(153));
        assert_eq!(freq_hz_to_amateur_5g_channel(5_815_000_000), Some(161));
        assert_eq!(freq_hz_to_amateur_5g_channel(5_816_000_000), Some(165));
        assert_eq!(freq_hz_to_amateur_5g_channel(5_835_000_000), Some(165));

        // Rejected out-of-band and excluded DFS 5 GHz channels and frequencies
        for bad_ch in [
            36, 40, 100, 128, 131, 132, 133, 136, 140, 144, 145, 169, 173, 177,
        ] {
            assert!(!is_amateur_5g_channel(bad_ch));
            assert_eq!(channel_to_freq_hz(bad_ch), None);
            assert_eq!(channel_band(bad_ch), None);
        }
        for bad_hz in [
            5_649_999_999,
            5_660_000_000,
            5_680_000_000,
            5_720_000_000,
            5_734_999_999,
            5_835_000_001,
            5_840_000_000,
            5_845_000_000,
            5_855_000_000,
        ] {
            assert_eq!(freq_hz_to_amateur_5g_channel(bad_hz), None);
            assert_eq!(freq_hz_to_amateur_channel(bad_hz), None);
        }
        assert_eq!(freq_hz_to_amateur_2g_channel(5_745_000_000), None);
        assert_eq!(freq_hz_to_amateur_5g_channel(2_412_000_000), None);
    }

    #[test]
    fn test_phy_rate_band_validation() {
        assert_eq!(
            PhyRate::default_for_band(RadioBand::Band2G),
            PhyRate::Rate1ML
        );
        assert_eq!(
            PhyRate::default_for_band(RadioBand::Band5G),
            PhyRate::Rate6M
        );

        assert!(PhyRate::Rate1ML.is_valid_for_band(RadioBand::Band2G));
        assert!(PhyRate::RateLr512K.is_valid_for_band(RadioBand::Band2G));
        assert!(PhyRate::Rate6M.is_valid_for_band(RadioBand::Band2G));
        assert!(PhyRate::RateMcs0Lgi.is_valid_for_band(RadioBand::Band2G));

        assert!(!PhyRate::Rate1ML.is_valid_for_band(RadioBand::Band5G));
        assert!(!PhyRate::Rate2ML.is_valid_for_band(RadioBand::Band5G));
        assert!(!PhyRate::Rate5_5ML.is_valid_for_band(RadioBand::Band5G));
        assert!(!PhyRate::Rate11ML.is_valid_for_band(RadioBand::Band5G));
        assert!(!PhyRate::RateLr512K.is_valid_for_band(RadioBand::Band5G));
        assert!(!PhyRate::RateLr250K.is_valid_for_band(RadioBand::Band5G));
        assert!(PhyRate::Rate6M.is_valid_for_band(RadioBand::Band5G));
        assert!(PhyRate::Rate54M.is_valid_for_band(RadioBand::Band5G));
        assert!(PhyRate::RateMcs0Lgi.is_valid_for_band(RadioBand::Band5G));
        assert!(PhyRate::RateMcs7Lgi.is_valid_for_band(RadioBand::Band5G));
    }

    #[test]
    fn test_kiss_roundtrip_with_escapes() {
        let input = [0x00, FEND, 0x41, FESC, 0x42, TFEND, TFESC];
        let mut encoded = [0u8; 32];
        let enc_len = encode_kiss_frame(&input, &mut encoded).unwrap();

        let mut decoder = KissStreamDecoder::<64>::new();
        let mut decoded = None;
        for &b in &encoded[..enc_len] {
            if let Some(frame) = decoder.push_byte(b) {
                decoded = Some(frame.to_vec());
            }
        }
        assert_eq!(decoded.as_deref(), Some(&input[..]));
    }

    #[test]
    fn test_hardware_command_roundtrip() {
        let cmds = [
            HardwareCommand::SetChannel(3),
            HardwareCommand::SetFrequencyHz(2_422_000_000),
            HardwareCommand::SetTxPowerQdbm(60),
            HardwareCommand::SetPhyRate(PhyRate::RateLr512K),
            HardwareCommand::SetPeerMac([0x48, 0x27, 0xE2, 0xE4, 0x74, 0x2C]),
            HardwareCommand::GetPeerMac,
            HardwareCommand::PeerMac([0x48, 0x27, 0xE2, 0xE4, 0x74, 0x2C]),
            HardwareCommand::SetUartBaud(921_600),
            HardwareCommand::GetStatus,
            HardwareCommand::Status {
                channel: 3,
                tx_power_qdbm: 60,
                phy_rate: PhyRate::RateLr512K,
                rx_count: 12,
                tx_count: 34,
                last_rssi: -55,
                last_src_mac: [0xFC, 0xB4, 0x67, 0x74, 0x32, 0x84],
            },
        ];

        let mut buf = [0u8; 32];
        for cmd in cmds {
            let n = cmd.encode(&mut buf).unwrap();
            let decoded = HardwareCommand::decode(&buf[..n]).unwrap();
            assert_eq!(decoded, cmd);
        }

        assert!(is_valid_uart_baud(115_200));
        assert!(is_valid_uart_baud(921_600));
        assert!(!is_valid_uart_baud(12_345));
    }

    #[test]
    fn test_kiss_command_type_byte() {
        assert_eq!(
            KissCommand::from_type_byte(0x00),
            Some(KissCommand::DataFrame)
        );
        assert_eq!(
            KissCommand::from_type_byte(0x01),
            Some(KissCommand::TxDelay)
        );
        assert_eq!(
            KissCommand::from_type_byte(0x02),
            Some(KissCommand::Persistence)
        );
        assert_eq!(
            KissCommand::from_type_byte(0x03),
            Some(KissCommand::SlotTime)
        );
        assert_eq!(KissCommand::from_type_byte(0x04), Some(KissCommand::TxTail));
        assert_eq!(
            KissCommand::from_type_byte(0x05),
            Some(KissCommand::FullDuplex)
        );
        assert_eq!(
            KissCommand::from_type_byte(0x06),
            Some(KissCommand::SetHardware)
        );
        assert_eq!(KissCommand::from_type_byte(0xFF), Some(KissCommand::Return));
        assert_eq!(KissCommand::from_type_byte(0x0F), None);
        assert_eq!(KissCommand::from_type_byte(0x10), None);
        assert_eq!(KissCommand::from_type_byte(0x26), None);
    }

    #[test]
    fn test_kiss_decoder_edge_cases_and_encode_bounds() {
        // Exact fit vs 1 byte short
        let input = [0x00, 0x01, FEND];
        let mut exact = [0u8; 6];
        assert_eq!(encode_kiss_frame(&input, &mut exact), Some(6));
        let mut short = [0u8; 5];
        assert_eq!(encode_kiss_frame(&input, &mut short), None);

        // Consecutive frames separated by a single FEND
        let mut stream = [0u8; 16];
        stream[0] = FEND;
        stream[1] = 0x00;
        stream[2] = b'A';
        stream[3] = FEND;
        stream[4] = 0x00;
        stream[5] = b'B';
        stream[6] = FEND;
        let mut dec = KissStreamDecoder::<4>::new();
        let mut frames = [0u8; 2];
        let mut count = 0;
        for &b in &stream[..7] {
            if let Some(f) = dec.push_byte(b) {
                frames[count] = f[1];
                count += 1;
            }
        }
        assert_eq!(count, 2);
        assert_eq!(frames, [b'A', b'B']);

        // Overflow drops frame and recovers cleanly at next FEND
        let mut ovf = KissStreamDecoder::<2>::new();
        assert!(ovf.push_byte(FEND).is_none());
        assert!(ovf.push_byte(0x00).is_none());
        assert!(ovf.push_byte(0x01).is_none());
        assert!(ovf.push_byte(0x02).is_none());
        assert!(ovf.push_byte(FEND).is_none()); // dropped oversized frame
        assert!(ovf.push_byte(0x00).is_none());
        assert!(ovf.push_byte(0x42).is_none());
        assert_eq!(ovf.push_byte(FEND), Some(&[0x00, 0x42][..]));

        // Truncated HardwareCommand and legacy 13-byte Status decode
        assert!(HardwareCommand::decode(&[]).is_none());
        assert!(HardwareCommand::decode(&[HardwareCommand::SUB_SET_CHANNEL]).is_none());
        assert!(HardwareCommand::decode(&[HardwareCommand::SUB_SET_FREQ_HZ, 0, 1]).is_none());
        let legacy_status = [
            HardwareCommand::SUB_STATUS_RESP,
            1,
            80,
            PhyRate::Rate1ML as u8,
            0,
            0,
            0,
            3,
            0,
            0,
            0,
            4,
            (-42i8) as u8,
        ];
        assert_eq!(
            HardwareCommand::decode(&legacy_status),
            Some(HardwareCommand::Status {
                channel: 1,
                tx_power_qdbm: 80,
                phy_rate: PhyRate::Rate1ML,
                rx_count: 3,
                tx_count: 4,
                last_rssi: -42,
                last_src_mac: [0u8; 6],
            })
        );
    }
}
