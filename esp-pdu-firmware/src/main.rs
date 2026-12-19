#![no_std]
#![no_main]

extern crate alloc;

#[cfg(not(any(feature = "esp32", feature = "esp32s3", feature = "esp32c5")))]
compile_error!("Select exactly one chip feature: `esp32`, `esp32s3`, or `esp32c5`.");

#[cfg(any(
    all(feature = "esp32", feature = "esp32s3"),
    all(feature = "esp32", feature = "esp32c5"),
    all(feature = "esp32s3", feature = "esp32c5"),
))]
compile_error!("Chip features `esp32`, `esp32s3`, and `esp32c5` are mutually exclusive.");

#[cfg(not(any(feature = "band-2g", feature = "band-5g")))]
compile_error!("Select exactly one band feature: `band-2g` or `band-5g`.");

#[cfg(all(feature = "band-5g", feature = "band-2g"))]
compile_error!("Band features `band-2g` and `band-5g` are mutually exclusive.");

#[cfg(all(feature = "band-5g", not(feature = "esp32c5")))]
compile_error!("Feature `band-5g` is only supported on `esp32c5`.");

#[cfg(feature = "ble-kiss")]
mod ble_kiss;

use core::sync::atomic::{AtomicI8, AtomicU8, AtomicU32, Ordering};
use embassy_executor::Spawner;
#[cfg(not(feature = "ble-kiss"))]
use embassy_futures::join::join3;
#[cfg(feature = "ble-kiss")]
use embassy_futures::join::join4;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::{Duration, Timer};
use esp_hal::Async;
use esp_hal::clock::CpuClock;
use esp_hal::rng::Rng;
use esp_hal::timer::timg::{MwdtStage, TimerGroup};
#[cfg(any(feature = "esp32", feature = "esp32s3"))]
use esp_hal::uart::{Config as UartConfig, Uart};
#[cfg(feature = "esp32c5")]
use esp_hal::usb::usb_serial_jtag::{UsbSerialJtag, UsbSerialJtagRx, UsbSerialJtagTx};
#[cfg(feature = "band-2g")]
use esp_pdu_protocol::DEFAULT_2G_CHANNEL;
#[cfg(feature = "band-5g")]
use esp_pdu_protocol::DEFAULT_5G_CHANNEL;
use esp_pdu_protocol::{
    HardwareCommand, KissCommand, KissStreamDecoder, MAX_ESPNOW_PDU_LEN, MAX_KISS_FRAME_LEN,
    MAX_TX_POWER_QDBM, MIN_TX_POWER_QDBM, PhyRate, RadioBand, encode_kiss_frame,
    is_valid_uart_baud,
};
use esp_radio::esp_now::{
    BROADCAST_ADDRESS, EspNowManager, EspNowSender, EspNowWifiInterface, PeerInfo, PhyMode,
    RateConfig, WifiPhyRate,
};
#[cfg(feature = "esp32c5")]
use esp_radio::wifi::BandMode;
use esp_radio::wifi::{
    Config as WifiConfig, ControllerConfig, CountryInfo, Protocol, Protocols, WifiController,
};

esp_bootloader_esp_idf::esp_app_desc!();

/// Maximum encoded KISS frame size: FEND + up to 2*(1 + 250) + FEND.
pub const MAX_ENCODED_KISS_LEN: usize = MAX_KISS_FRAME_LEN * 2 + 2;

#[cfg(feature = "band-2g")]
const ACTIVE_BAND: RadioBand = RadioBand::Band2G;
#[cfg(feature = "band-5g")]
const ACTIVE_BAND: RadioBand = RadioBand::Band5G;

#[cfg(feature = "band-2g")]
const DEFAULT_CHANNEL: u8 = DEFAULT_2G_CHANNEL;
#[cfg(feature = "band-5g")]
const DEFAULT_CHANNEL: u8 = DEFAULT_5G_CHANNEL;

const DEFAULT_PHY_RATE: PhyRate = PhyRate::default_for_band(ACTIVE_BAND);

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    // Reset cleanly without writing text onto the binary KISS serial stream.
    esp_hal::system::software_reset();
}

#[derive(Clone)]
pub struct KissFrameBuf {
    pub data: [u8; MAX_KISS_FRAME_LEN],
    pub len: usize,
    #[cfg(any(feature = "esp32", feature = "esp32s3"))]
    pub post_tx_baud: Option<u32>,
}

impl KissFrameBuf {
    pub const fn new() -> Self {
        Self {
            data: [0u8; MAX_KISS_FRAME_LEN],
            len: 0,
            #[cfg(any(feature = "esp32", feature = "esp32s3"))]
            post_tx_baud: None,
        }
    }
}

static SERIAL_TX_QUEUE: Channel<CriticalSectionRawMutex, KissFrameBuf, 24> = Channel::new();
pub static ESPNOW_TX_QUEUE: Channel<CriticalSectionRawMutex, KissFrameBuf, 16> = Channel::new();

struct SharedRadioState {
    channel: AtomicU8,
    tx_power_qdbm: AtomicU8,
    phy_rate: AtomicU8,
    rx_count: AtomicU32,
    tx_count: AtomicU32,
    last_rssi: AtomicI8,
    last_src_mac: [AtomicU8; 6],
}

impl SharedRadioState {
    const fn new() -> Self {
        Self {
            channel: AtomicU8::new(DEFAULT_CHANNEL),
            tx_power_qdbm: AtomicU8::new(MAX_TX_POWER_QDBM),
            phy_rate: AtomicU8::new(DEFAULT_PHY_RATE as u8),
            rx_count: AtomicU32::new(0),
            tx_count: AtomicU32::new(0),
            last_rssi: AtomicI8::new(0),
            last_src_mac: [const { AtomicU8::new(0) }; 6],
        }
    }
}

struct TxConfig {
    tx_peer: [u8; 6],
    tx_delay_10ms: u8,
    persistence: u8,
    slot_time_10ms: u8,
    tx_tail_10ms: u8,
    full_duplex: bool,
}

impl Default for TxConfig {
    fn default() -> Self {
        Self {
            tx_peer: BROADCAST_ADDRESS,
            tx_delay_10ms: 0,
            persistence: 63,
            slot_time_10ms: 0,
            tx_tail_10ms: 0,
            full_duplex: false,
        }
    }
}

fn is_channel_allowed(channel: u8) -> bool {
    match ACTIVE_BAND {
        RadioBand::Band2G => esp_pdu_protocol::is_amateur_2g_channel(channel),
        RadioBand::Band5G => esp_pdu_protocol::is_amateur_5g_channel(channel),
    }
}

fn freq_hz_to_allowed_channel(hz: u64) -> Option<u8> {
    match ACTIVE_BAND {
        RadioBand::Band2G => esp_pdu_protocol::freq_hz_to_amateur_2g_channel(hz),
        RadioBand::Band5G => esp_pdu_protocol::freq_hz_to_amateur_5g_channel(hz),
    }
}

fn phy_rate_to_wifi(rate: PhyRate) -> WifiPhyRate {
    match rate {
        PhyRate::Rate1ML => WifiPhyRate::Rate1mL,
        PhyRate::Rate2ML => WifiPhyRate::Rate2m,
        PhyRate::Rate5_5ML => WifiPhyRate::Rate5mL,
        PhyRate::Rate11ML => WifiPhyRate::Rate11mL,
        PhyRate::Rate6M => WifiPhyRate::Rate6m,
        PhyRate::Rate9M => WifiPhyRate::Rate9m,
        PhyRate::Rate12M => WifiPhyRate::Rate12m,
        PhyRate::Rate18M => WifiPhyRate::Rate18m,
        PhyRate::Rate24M => WifiPhyRate::Rate24m,
        PhyRate::Rate36M => WifiPhyRate::Rate36m,
        PhyRate::Rate48M => WifiPhyRate::Rate48m,
        PhyRate::Rate54M => WifiPhyRate::Rate54m,
        PhyRate::RateMcs0Lgi => WifiPhyRate::RateMcs0Lgi,
        PhyRate::RateMcs1Lgi => WifiPhyRate::RateMcs1Lgi,
        PhyRate::RateMcs2Lgi => WifiPhyRate::RateMcs2Lgi,
        PhyRate::RateMcs3Lgi => WifiPhyRate::RateMcs3Lgi,
        PhyRate::RateMcs4Lgi => WifiPhyRate::RateMcs4Lgi,
        PhyRate::RateMcs5Lgi => WifiPhyRate::RateMcs5Lgi,
        PhyRate::RateMcs6Lgi => WifiPhyRate::RateMcs6Lgi,
        PhyRate::RateMcs7Lgi => WifiPhyRate::RateMcs7Lgi,
        PhyRate::RateLr512K => WifiPhyRate::RateLora500k,
        PhyRate::RateLr250K => WifiPhyRate::RateLora250k,
    }
}

fn phy_rate_to_mode(rate: PhyRate) -> PhyMode {
    match rate {
        PhyRate::Rate1ML | PhyRate::Rate2ML | PhyRate::Rate5_5ML | PhyRate::Rate11ML => {
            PhyMode::_11b
        }
        PhyRate::Rate6M
        | PhyRate::Rate9M
        | PhyRate::Rate12M
        | PhyRate::Rate18M
        | PhyRate::Rate24M
        | PhyRate::Rate36M
        | PhyRate::Rate48M
        | PhyRate::Rate54M => match ACTIVE_BAND {
            RadioBand::Band2G => PhyMode::_11g,
            RadioBand::Band5G => PhyMode::_11a,
        },
        PhyRate::RateMcs0Lgi
        | PhyRate::RateMcs1Lgi
        | PhyRate::RateMcs2Lgi
        | PhyRate::RateMcs3Lgi
        | PhyRate::RateMcs4Lgi
        | PhyRate::RateMcs5Lgi
        | PhyRate::RateMcs6Lgi
        | PhyRate::RateMcs7Lgi => PhyMode::Ht20,
        PhyRate::RateLr512K | PhyRate::RateLr250K => PhyMode::Lr,
    }
}

fn apply_channel(manager: &EspNowManager, channel: u8) -> bool {
    if !is_channel_allowed(channel) {
        return false;
    }
    manager.set_channel(channel).is_ok()
}

fn apply_tx_power(wifi_controller: &mut WifiController<'_>, qdbm: u8) -> Option<u8> {
    let clamped = qdbm.clamp(MIN_TX_POWER_QDBM, MAX_TX_POWER_QDBM);
    wifi_controller
        .set_max_tx_power(clamped as i8)
        .ok()
        .map(|()| clamped)
}

#[cfg(feature = "band-2g")]
fn protocols_for_2g_rate(rate: PhyRate) -> Protocols {
    if rate.is_long_range() {
        Protocols::default().with_2_4(Protocol::LR.into())
    } else {
        Protocols::default().with_2_4(Protocol::B | Protocol::G | Protocol::N)
    }
}

fn apply_phy_rate(
    wifi_controller: &mut WifiController<'_>,
    manager: &EspNowManager,
    peer: &[u8; 6],
    rate: PhyRate,
    prev_rate: PhyRate,
) -> bool {
    if !rate.is_valid_for_band(ACTIVE_BAND) {
        return false;
    }

    #[cfg(feature = "band-2g")]
    let proto_ok = wifi_controller
        .set_protocols(protocols_for_2g_rate(rate))
        .is_ok();

    #[cfg(feature = "band-5g")]
    let proto_ok = {
        let protos = Protocols::default().with_5(Protocol::A | Protocol::AC | Protocol::AX);
        wifi_controller.set_protocols(protos).is_ok()
    };

    if !proto_ok {
        return false;
    }

    let ok = manager
        .set_peer_rate(
            peer,
            RateConfig {
                phy_mode: phy_rate_to_mode(rate),
                rate: phy_rate_to_wifi(rate),
                ersu: false,
                dcm: false,
            },
        )
        .is_ok();

    if !ok {
        // Restore previous protocol mask so Wi-Fi mode never desyncs from `shared.phy_rate`.
        #[cfg(feature = "band-2g")]
        {
            let _ = wifi_controller.set_protocols(protocols_for_2g_rate(prev_rate));
        }
        #[cfg(feature = "band-5g")]
        let _ = prev_rate;
    }

    ok
}

pub(crate) fn feed_kiss_bytes(
    decoder: &mut KissStreamDecoder<MAX_KISS_FRAME_LEN>,
    data: &[u8],
    reject_uart_baud: bool,
) {
    for &b in data {
        if let Some(frame) = decoder.push_byte(b)
            && frame.len() <= MAX_KISS_FRAME_LEN
        {
            if reject_uart_baud
                && KissCommand::from_type_byte(frame[0]) == Some(KissCommand::SetHardware)
                && matches!(
                    HardwareCommand::decode(&frame[1..]),
                    Some(HardwareCommand::SetUartBaud(_))
                )
            {
                continue;
            }
            let mut msg = KissFrameBuf::new();
            msg.len = frame.len();
            msg.data[..frame.len()].copy_from_slice(frame);
            let _ = ESPNOW_TX_QUEUE.try_send(msg);
        }
    }
}

fn dispatch_to_hosts(msg: KissFrameBuf) {
    #[cfg(feature = "ble-kiss")]
    if ble_kiss::is_ble_subscribed() {
        let _ = ble_kiss::BLE_TX_QUEUE.try_send(msg.clone());
    }
    let _ = SERIAL_TX_QUEUE.try_send(msg);
}

#[cfg(any(feature = "esp32", feature = "esp32s3"))]
#[embassy_executor::task]
async fn uart_io_task(mut uart: Uart<'static, Async>) {
    use embassy_futures::select::{Either, select};

    let mut decoder = KissStreamDecoder::<MAX_KISS_FRAME_LEN>::new();
    let mut byte_buf = [0u8; 64];
    let mut encoded = [0u8; MAX_ENCODED_KISS_LEN];

    loop {
        match select(uart.read_async(&mut byte_buf), SERIAL_TX_QUEUE.receive()).await {
            Either::First(Ok(n)) if n > 0 => {
                feed_kiss_bytes(&mut decoder, &byte_buf[..n], false);
            }
            Either::First(Ok(_)) => {}
            Either::First(Err(_)) => {
                Timer::after(Duration::from_millis(5)).await;
            }
            Either::Second(frame) => {
                if let Some(enc_len) = encode_kiss_frame(&frame.data[..frame.len], &mut encoded) {
                    let mut offset = 0;
                    while offset < enc_len {
                        match uart.write_async(&encoded[offset..enc_len]).await {
                            Ok(written) if written > 0 => offset += written,
                            _ => break,
                        }
                    }
                    let _ = uart.flush_async().await;
                }
                if let Some(new_baud) = frame.post_tx_baud {
                    // Use Uart::apply_config (not UartTx::apply_config) so the baud divider updates.
                    Timer::after(Duration::from_millis(20)).await;
                    let _ = uart.apply_config(&UartConfig::default().with_baudrate(new_baud));
                }
            }
        }
    }
}

#[cfg(feature = "esp32c5")]
#[embassy_executor::task]
async fn serial_rx_task(mut rx: UsbSerialJtagRx<'static, Async>) {
    use embedded_io_async::Read;
    let mut decoder = KissStreamDecoder::<MAX_KISS_FRAME_LEN>::new();
    let mut byte_buf = [0u8; 64];

    loop {
        match rx.read(&mut byte_buf).await {
            Ok(n) if n > 0 => {
                feed_kiss_bytes(&mut decoder, &byte_buf[..n], false);
            }
            Ok(_) => {}
            Err(_) => {
                Timer::after(Duration::from_millis(5)).await;
            }
        }
    }
}

#[cfg(feature = "esp32c5")]
#[embassy_executor::task]
async fn serial_tx_task(mut tx: UsbSerialJtagTx<'static, Async>) {
    let mut encoded = [0u8; MAX_ENCODED_KISS_LEN];
    loop {
        let frame = SERIAL_TX_QUEUE.receive().await;
        if let Some(enc_len) = encode_kiss_frame(&frame.data[..frame.len], &mut encoded) {
            // Timeout writes so a disconnected USB host never stalls ESP-NOW RX or BLE KISS.
            let write_fut = async {
                let mut offset = 0;
                while offset < enc_len {
                    match embedded_io_async::Write::write(&mut tx, &encoded[offset..enc_len]).await
                    {
                        Ok(written) if written > 0 => offset += written,
                        _ => break,
                    }
                }
                let _ = embedded_io_async::Write::flush(&mut tx).await;
            };
            let _ = embassy_time::with_timeout(Duration::from_millis(50), write_fut).await;
        }
    }
}

fn build_hw_cmd_frame(cmd: HardwareCommand) -> Option<KissFrameBuf> {
    let mut msg = KissFrameBuf::new();
    msg.data[0] = KissCommand::SetHardware as u8;
    let n = cmd.encode(&mut msg.data[1..])?;
    msg.len = 1 + n;
    Some(msg)
}

fn send_hw_cmd_to_hosts(cmd: HardwareCommand) {
    if let Some(msg) = build_hw_cmd_frame(cmd) {
        dispatch_to_hosts(msg);
    }
}

fn build_status_frame(shared: &SharedRadioState) -> Option<KissFrameBuf> {
    let mut last_src_mac = [0u8; 6];
    for (i, slot) in last_src_mac.iter_mut().enumerate() {
        *slot = shared.last_src_mac[i].load(Ordering::Relaxed);
    }
    build_hw_cmd_frame(HardwareCommand::Status {
        channel: shared.channel.load(Ordering::Relaxed),
        tx_power_qdbm: shared.tx_power_qdbm.load(Ordering::Relaxed),
        phy_rate: PhyRate::from_u8(shared.phy_rate.load(Ordering::Relaxed))
            .unwrap_or(DEFAULT_PHY_RATE),
        rx_count: shared.rx_count.load(Ordering::Relaxed),
        tx_count: shared.tx_count.load(Ordering::Relaxed),
        last_rssi: shared.last_rssi.load(Ordering::Relaxed),
        last_src_mac,
    })
}

fn send_status_to_hosts(shared: &SharedRadioState) {
    if let Some(msg) = build_status_frame(shared) {
        dispatch_to_hosts(msg);
    }
}

fn send_status_to_hosts_with_baud(shared: &SharedRadioState, post_tx_baud: Option<u32>) {
    #[cfg_attr(feature = "esp32c5", allow(unused_mut))]
    if let Some(mut msg) = build_status_frame(shared) {
        #[cfg(any(feature = "esp32", feature = "esp32s3"))]
        {
            msg.post_tx_baud = post_tx_baud;
        }
        #[cfg(feature = "esp32c5")]
        let _ = post_tx_baud;
        dispatch_to_hosts(msg);
    }
}

fn handle_hw_command(
    hw_cmd: HardwareCommand,
    wifi_controller: &mut WifiController<'_>,
    manager: &EspNowManager,
    tx_cfg: &mut TxConfig,
    shared: &SharedRadioState,
) {
    match hw_cmd {
        HardwareCommand::SetChannel(ch) => {
            if apply_channel(manager, ch) {
                shared.channel.store(ch, Ordering::Relaxed);
            }
            send_status_to_hosts(shared);
        }
        HardwareCommand::SetFrequencyHz(hz) => {
            if let Some(ch) = freq_hz_to_allowed_channel(hz)
                && apply_channel(manager, ch)
            {
                shared.channel.store(ch, Ordering::Relaxed);
            }
            send_status_to_hosts(shared);
        }
        HardwareCommand::SetTxPowerQdbm(qdbm) => {
            if let Some(applied) = apply_tx_power(wifi_controller, qdbm) {
                shared.tx_power_qdbm.store(applied, Ordering::Relaxed);
            }
            send_status_to_hosts(shared);
        }
        HardwareCommand::SetPhyRate(rate) => {
            let prev_rate = PhyRate::from_u8(shared.phy_rate.load(Ordering::Relaxed))
                .unwrap_or(DEFAULT_PHY_RATE);
            if apply_phy_rate(wifi_controller, manager, &tx_cfg.tx_peer, rate, prev_rate) {
                shared.phy_rate.store(rate as u8, Ordering::Relaxed);
            }
            send_status_to_hosts(shared);
        }
        HardwareCommand::SetPeerMac(mac) => {
            // Add the new peer before removing the previous unicast peer so a
            // failed add never leaves `tx_cfg.tx_peer` pointing at a missing peer.
            let old_peer = tx_cfg.tx_peer;
            let peer_ok = if mac == BROADCAST_ADDRESS || manager.peer_exists(&mac) {
                true
            } else {
                manager
                    .add_peer(PeerInfo {
                        interface: EspNowWifiInterface::Station,
                        peer_address: mac,
                        lmk: None,
                        channel: None,
                        encrypt: false,
                    })
                    .is_ok()
            };
            if peer_ok {
                tx_cfg.tx_peer = mac;
                let active_rate = PhyRate::from_u8(shared.phy_rate.load(Ordering::Relaxed))
                    .unwrap_or(DEFAULT_PHY_RATE);
                let _ = apply_phy_rate(
                    wifi_controller,
                    manager,
                    &tx_cfg.tx_peer,
                    active_rate,
                    active_rate,
                );
                if old_peer != BROADCAST_ADDRESS && old_peer != mac {
                    let _ = manager.remove_peer(&old_peer);
                }
            }
            send_status_to_hosts(shared);
        }
        HardwareCommand::GetPeerMac => {
            send_hw_cmd_to_hosts(HardwareCommand::PeerMac(tx_cfg.tx_peer));
        }
        HardwareCommand::SetUartBaud(baud) => {
            let post_tx_baud = is_valid_uart_baud(baud).then_some(baud);
            send_status_to_hosts_with_baud(shared, post_tx_baud);
        }
        HardwareCommand::GetStatus => {
            send_status_to_hosts(shared);
        }
        HardwareCommand::PeerMac(_) | HardwareCommand::Status { .. } => {}
    }
}

async fn handle_kiss_frame(
    frame: &KissFrameBuf,
    rng: &Rng,
    wifi_controller: &mut WifiController<'_>,
    manager: &EspNowManager,
    sender: &mut EspNowSender,
    tx_cfg: &mut TxConfig,
    shared: &SharedRadioState,
) {
    if frame.len == 0 {
        return;
    }
    let Some(cmd) = KissCommand::from_type_byte(frame.data[0]) else {
        return;
    };
    let payload = &frame.data[1..frame.len];
    match cmd {
        KissCommand::DataFrame => {
            if !payload.is_empty() && payload.len() <= MAX_ESPNOW_PDU_LEN {
                if !tx_cfg.full_duplex && tx_cfg.slot_time_10ms > 0 {
                    let slot_ms = u64::from(tx_cfg.slot_time_10ms) * 10;
                    for _ in 0..16 {
                        if (rng.random() & 0xFF) as u8 <= tx_cfg.persistence {
                            break;
                        }
                        Timer::after(Duration::from_millis(slot_ms)).await;
                    }
                }
                if tx_cfg.tx_delay_10ms > 0 {
                    Timer::after(Duration::from_millis(u64::from(tx_cfg.tx_delay_10ms) * 10)).await;
                }
                if sender.send_async(&tx_cfg.tx_peer, payload).await.is_ok() {
                    shared.tx_count.fetch_add(1, Ordering::Relaxed);
                }
                if tx_cfg.tx_tail_10ms > 0 {
                    Timer::after(Duration::from_millis(u64::from(tx_cfg.tx_tail_10ms) * 10)).await;
                }
            }
        }
        KissCommand::TxDelay => {
            if let Some(&v) = payload.first() {
                tx_cfg.tx_delay_10ms = v;
            }
        }
        KissCommand::Persistence => {
            if let Some(&v) = payload.first() {
                tx_cfg.persistence = v;
            }
        }
        KissCommand::SlotTime => {
            if let Some(&v) = payload.first() {
                tx_cfg.slot_time_10ms = v;
            }
        }
        KissCommand::TxTail => {
            if let Some(&v) = payload.first() {
                tx_cfg.tx_tail_10ms = v;
            }
        }
        KissCommand::FullDuplex => {
            if let Some(&v) = payload.first() {
                tx_cfg.full_duplex = v != 0;
            }
        }
        KissCommand::SetHardware => {
            if let Some(hw_cmd) = HardwareCommand::decode(payload) {
                handle_hw_command(hw_cmd, wifi_controller, manager, tx_cfg, shared);
            }
        }
        KissCommand::Return => {}
    }
}

#[esp_rtos::main]
async fn main(spawner: Spawner) {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    // Internal heap sized for Wi-Fi (+ BLE coex when enabled).
    #[cfg(feature = "ble-kiss")]
    esp_alloc::heap_allocator!(size: 128 * 1024);
    #[cfg(not(feature = "ble-kiss"))]
    esp_alloc::heap_allocator!(size: 72 * 1024);

    let timg0 = TimerGroup::new(peripherals.TIMG0);
    let mut wdt0 = timg0.wdt;
    wdt0.set_timeout(
        MwdtStage::Stage0,
        esp_hal::time::Duration::from_millis(8_000),
    );
    wdt0.enable();
    // esp-hal 1.2.3 omits `esp32c5` from `wdt_conf_update_en` in `Wdt::set_timeout` /
    // `set_wdt_enabled`, leaving the bootloader's ~550 ms flashboot WDT active until latched.
    // Fixed upstream in esp-hal 1.3.0 (`#[cfg(timergroup_wdt_has_conf_update)]`).
    #[cfg(feature = "esp32c5")]
    {
        let tg0 = esp_hal::peripherals::TIMG0::regs();
        tg0.wdtwprotect()
            .write(|w| unsafe { w.wdt_wkey().bits(0x50D8_3AA1) });
        tg0.wdtconfig0()
            .modify(|_, w| w.wdt_conf_update_en().set_bit());
        tg0.wdtwprotect().write(|w| unsafe { w.wdt_wkey().bits(0) });
    }
    wdt0.feed();
    esp_rtos::start(timg0.timer0, peripherals.FROM_CPU_INTR0);

    // Serial host transport:
    // - ESP-WROOM-32: UART0 TX=GPIO1, RX=GPIO3
    // - Heltec WiFi Kit 32 V3.1 (ESP32-S3): UART0 TX=GPIO43, RX=GPIO44
    // - ESP32-C5: built-in USB Serial/JTAG peripheral
    #[cfg(feature = "esp32")]
    {
        let uart = Uart::new(
            peripherals.UART0,
            UartConfig::default().with_baudrate(115_200),
        )
        .unwrap()
        .with_rx(peripherals.GPIO3)
        .with_tx(peripherals.GPIO1)
        .into_async();
        spawner.spawn(uart_io_task(uart).unwrap());
    }

    #[cfg(feature = "esp32s3")]
    {
        let uart = Uart::new(
            peripherals.UART0,
            UartConfig::default().with_baudrate(115_200),
        )
        .unwrap()
        .with_rx(peripherals.GPIO44)
        .with_tx(peripherals.GPIO43)
        .into_async();
        spawner.spawn(uart_io_task(uart).unwrap());
    }

    #[cfg(feature = "esp32c5")]
    {
        let (serial_rx, serial_tx) = UsbSerialJtag::new(peripherals.USB_DEVICE)
            .into_async()
            .split();
        spawner.spawn(serial_rx_task(serial_rx).unwrap());
        spawner.spawn(serial_tx_task(serial_tx).unwrap());
    }

    let rng = Rng::new();
    // Always set the French (FR / ETSI / IARU Region 1) regulatory domain explicitly;
    // esp-radio defaults to "CN" if omitted.
    let controller_config = ControllerConfig::default()
        .with_country_info(CountryInfo::from(*b"FR"))
        .with_initial_config(WifiConfig::Station(Default::default()));
    let mut wifi_controller = WifiController::new(peripherals.WIFI, controller_config).unwrap();

    #[cfg(all(feature = "esp32c5", feature = "band-2g"))]
    wifi_controller.set_band_mode(BandMode::_2_4G).unwrap();
    #[cfg(all(feature = "esp32c5", feature = "band-5g"))]
    wifi_controller.set_band_mode(BandMode::_5G).unwrap();

    let esp_now = wifi_controller.esp_now();
    let (manager, mut sender, mut receiver) = esp_now.split();
    let shared = SharedRadioState::new();

    if apply_channel(&manager, DEFAULT_CHANNEL) {
        shared.channel.store(DEFAULT_CHANNEL, Ordering::Relaxed);
    } else {
        panic!("failed to set default channel");
    }
    if let Some(qdbm) = apply_tx_power(&mut wifi_controller, MAX_TX_POWER_QDBM) {
        shared.tx_power_qdbm.store(qdbm, Ordering::Relaxed);
    }
    if apply_phy_rate(
        &mut wifi_controller,
        &manager,
        &BROADCAST_ADDRESS,
        DEFAULT_PHY_RATE,
        DEFAULT_PHY_RATE,
    ) {
        shared
            .phy_rate
            .store(DEFAULT_PHY_RATE as u8, Ordering::Relaxed);
    } else {
        panic!("failed to set default PHY rate");
    }

    send_status_to_hosts(&shared);

    let tx_fut = async {
        let mut tx_cfg = TxConfig::default();
        loop {
            let frame = ESPNOW_TX_QUEUE.receive().await;
            handle_kiss_frame(
                &frame,
                &rng,
                &mut wifi_controller,
                &manager,
                &mut sender,
                &mut tx_cfg,
                &shared,
            )
            .await;
        }
    };

    let rx_fut = async {
        loop {
            let rx_data = receiver.receive_async().await;
            let data = rx_data.data();
            if !data.is_empty() && data.len() <= MAX_ESPNOW_PDU_LEN {
                shared.rx_count.fetch_add(1, Ordering::Relaxed);
                shared
                    .last_rssi
                    .store(rx_data.info.rx_control.rssi as i8, Ordering::Relaxed);
                for (i, &b) in rx_data.info.src_address.iter().enumerate() {
                    shared.last_src_mac[i].store(b, Ordering::Relaxed);
                }
                // Push Status + DataFrame atomically per queue so neither transport drops
                // only DataFrame and leaves an orphaned Status.
                let mut msg = KissFrameBuf::new();
                msg.len = 1 + data.len();
                msg.data[0] = KissCommand::DataFrame as u8;
                msg.data[1..msg.len].copy_from_slice(data);
                if let Some(status) = build_status_frame(&shared) {
                    #[cfg(feature = "ble-kiss")]
                    if ble_kiss::is_ble_subscribed() && ble_kiss::BLE_TX_QUEUE.free_capacity() >= 2
                    {
                        let _ = ble_kiss::BLE_TX_QUEUE.try_send(status.clone());
                        let _ = ble_kiss::BLE_TX_QUEUE.try_send(msg.clone());
                    }
                    if SERIAL_TX_QUEUE.free_capacity() >= 2 {
                        let _ = SERIAL_TX_QUEUE.try_send(status);
                        let _ = SERIAL_TX_QUEUE.try_send(msg);
                    }
                }
            }
        }
    };

    let wdt_fut = async {
        loop {
            wdt0.feed();
            Timer::after(Duration::from_secs(2)).await;
        }
    };

    #[cfg(feature = "ble-kiss")]
    join4(
        tx_fut,
        rx_fut,
        wdt_fut,
        ble_kiss::run_ble_kiss(peripherals.BT),
    )
    .await;
    #[cfg(not(feature = "ble-kiss"))]
    join3(tx_fut, rx_fut, wdt_fut).await;
}
