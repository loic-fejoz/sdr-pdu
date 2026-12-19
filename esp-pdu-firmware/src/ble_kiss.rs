use core::sync::atomic::{AtomicBool, Ordering};

use embassy_futures::join::join;
use embassy_futures::select::select;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use esp_hal::efuse;
use esp_hal::peripherals::BT;
use esp_pdu_protocol::{KissStreamDecoder, MAX_KISS_FRAME_LEN, encode_kiss_frame};
use esp_radio::ble::controller::BleConnector;
use trouble_host::prelude::*;

use crate::{KissFrameBuf, MAX_ENCODED_KISS_LEN, feed_kiss_bytes};

/// Mobilinkd / unofficial BLE KISS TNC service UUID (`00000001-ba2a-46c9-ae49-01b0961f68bb`),
/// in little-endian BLE advertising wire order.
const MOBILINKD_SVC_UUID_LE: [u8; 16] = [
    0xbb, 0x68, 0x1f, 0x96, 0xb0, 0x01, 0x49, 0xae, 0xc9, 0x46, 0x2a, 0xba, 0x01, 0x00, 0x00, 0x00,
];

/// Nordic UART Service (NUS) UUID (`6e400001-b5a3-f393-e0a9-e50e24dcca9e`),
/// in little-endian BLE advertising wire order.
const NUS_SVC_UUID_LE: [u8; 16] = [
    0x9e, 0xca, 0xdc, 0x24, 0x0e, 0xe5, 0xa9, 0xe0, 0x93, 0xf3, 0xa3, 0xb5, 0x01, 0x00, 0x40, 0x6e,
];

const CONNECTIONS_MAX: usize = 1;
const L2CAP_CHANNELS_MAX: usize = 2;
const GATT_BUF_LEN: usize = 256;

pub static BLE_TX_QUEUE: Channel<CriticalSectionRawMutex, KissFrameBuf, 24> = Channel::new();
static BLE_SUBSCRIBED: AtomicBool = AtomicBool::new(false);

pub fn is_ble_subscribed() -> bool {
    BLE_SUBSCRIBED.load(Ordering::Relaxed)
}

#[gatt_server]
struct KissGattServer {
    mobilinkd: MobilinkdKissService,
    nus: NordicUartService,
}

#[gatt_service(uuid = "00000001-ba2a-46c9-ae49-01b0961f68bb")]
struct MobilinkdKissService {
    /// Host -> TNC KISS stream (Write / Write Without Response).
    #[characteristic(
        uuid = "00000002-ba2a-46c9-ae49-01b0961f68bb",
        write,
        write_without_response,
        value = [0u8; GATT_BUF_LEN]
    )]
    rx: [u8; GATT_BUF_LEN],
    /// TNC -> Host KISS stream (Notify).
    #[characteristic(
        uuid = "00000003-ba2a-46c9-ae49-01b0961f68bb",
        notify,
        value = [0u8; GATT_BUF_LEN]
    )]
    tx: [u8; GATT_BUF_LEN],
}

#[gatt_service(uuid = "6e400001-b5a3-f393-e0a9-e50e24dcca9e")]
struct NordicUartService {
    /// Host -> TNC KISS stream (Write / Write Without Response).
    #[characteristic(
        uuid = "6e400002-b5a3-f393-e0a9-e50e24dcca9e",
        write,
        write_without_response,
        value = [0u8; GATT_BUF_LEN]
    )]
    rx: [u8; GATT_BUF_LEN],
    /// TNC -> Host KISS stream (Notify).
    #[characteristic(
        uuid = "6e400003-b5a3-f393-e0a9-e50e24dcca9e",
        notify,
        value = [0u8; GATT_BUF_LEN]
    )]
    tx: [u8; GATT_BUF_LEN],
}

#[cfg(feature = "ble-encrypted")]
fn is_link_encrypted<P: PacketPool>(conn: &GattConnection<'_, '_, P>) -> bool {
    conn.raw().security_level().is_ok_and(|lvl| lvl.encrypted())
}

fn hex_nibble(n: u8) -> u8 {
    match n & 0x0F {
        0..=9 => b'0' + (n & 0x0F),
        v => b'A' + (v - 10),
    }
}

fn make_device_name(mac: &[u8; 6]) -> [u8; 12] {
    let mut name = *b"ESP-PDU-0000";
    name[8] = hex_nibble(mac[4] >> 4);
    name[9] = hex_nibble(mac[4]);
    name[10] = hex_nibble(mac[5] >> 4);
    name[11] = hex_nibble(mac[5]);
    name
}

fn sync_ble_subscribed(mob_sub: &AtomicBool, nus_sub: &AtomicBool) {
    BLE_SUBSCRIBED.store(
        mob_sub.load(Ordering::Relaxed) || nus_sub.load(Ordering::Relaxed),
        Ordering::Relaxed,
    );
}

fn drain_ble_tx_queue() {
    while BLE_TX_QUEUE.try_receive().is_ok() {}
}

pub async fn run_ble_kiss(bt: BT<'static>) {
    let mac = efuse::interface_mac_address(efuse::InterfaceMacAddress::Bluetooth);
    let mut mac_bytes = [0u8; 6];
    mac_bytes.copy_from_slice(&mac.as_bytes()[..6]);
    let device_name = make_device_name(&mac_bytes);
    let device_name_str = core::str::from_utf8(&device_name).unwrap_or("ESP-PDU-TNC");

    // Static random address requires the two MSBs of the most significant byte to be 11.
    let mut addr_bytes = mac_bytes;
    addr_bytes.reverse();
    addr_bytes[5] |= 0xC0;
    let address = Address::random(addr_bytes);

    let connector = BleConnector::new(bt, Default::default()).unwrap();
    let controller: ExternalController<BleConnector<'static>, 20> =
        ExternalController::new(connector);

    let mut resources: HostResources<
        ExternalController<BleConnector<'static>, 20>,
        DefaultPacketPool,
        CONNECTIONS_MAX,
        L2CAP_CHANNELS_MAX,
    > = HostResources::new();
    let stack = trouble_host::new(controller, &mut resources)
        .set_random_address(address)
        .build();
    let mut peripheral = stack.peripheral();
    let mut runner = stack.runner();

    let server = KissGattServer::new_with_config(GapConfig::Peripheral(PeripheralConfig {
        name: device_name_str,
        appearance: &appearance::UNKNOWN,
    }))
    .unwrap();

    let mut adv_data = [0u8; 31];
    let adv_len = AdStructure::encode_slice(
        &[
            AdStructure::Flags(LE_GENERAL_DISCOVERABLE | BR_EDR_NOT_SUPPORTED),
            AdStructure::CompleteServiceUuids128(&[MOBILINKD_SVC_UUID_LE]),
        ],
        &mut adv_data,
    )
    .unwrap();

    let mut scan_data = [0u8; 31];
    let scan_len = AdStructure::encode_slice(
        &[
            AdStructure::ShortenedLocalName(b"ESP-PDU"),
            AdStructure::CompleteServiceUuids128(&[NUS_SVC_UUID_LE]),
        ],
        &mut scan_data,
    )
    .unwrap();

    let mob_rx_handle = server.mobilinkd.rx.handle;
    let mob_tx_cccd_handle = server.mobilinkd.tx.cccd_handle;
    let nus_rx_handle = server.nus.rx.handle;
    let nus_tx_cccd_handle = server.nus.tx.cccd_handle;

    let runner_fut = async {
        loop {
            let _ = runner.run().await;
            // Back off if the HCI runner exits with a persistent controller error.
            embassy_time::Timer::after(embassy_time::Duration::from_millis(200)).await;
        }
    };

    let peripheral_fut = async {
        let mut encoded = [0u8; MAX_ENCODED_KISS_LEN];
        loop {
            BLE_SUBSCRIBED.store(false, Ordering::Relaxed);
            drain_ble_tx_queue();

            let Ok(advertiser) = peripheral
                .advertise(
                    &Default::default(),
                    Advertisement::ConnectableScannableUndirected {
                        adv_data: &adv_data[..adv_len],
                        scan_data: &scan_data[..scan_len],
                    },
                )
                .await
            else {
                embassy_time::Timer::after(embassy_time::Duration::from_millis(200)).await;
                continue;
            };

            let Ok(conn) = advertiser.accept().await else {
                continue;
            };
            #[cfg(feature = "ble-encrypted")]
            {
                // Non-bonded encrypted LESC pairing avoids stale-bond lockouts after reboot
                // because HostResources stores bond keys only in RAM (no flash/NVS persistence).
                let _ = conn.set_bondable(false);
                let _ = conn.request_security();
            }
            let Ok(gatt_conn) = conn.with_attribute_server(&server) else {
                continue;
            };

            let mut mob_decoder = KissStreamDecoder::<MAX_KISS_FRAME_LEN>::new();
            let mut nus_decoder = KissStreamDecoder::<MAX_KISS_FRAME_LEN>::new();
            let mob_sub = AtomicBool::new(false);
            let nus_sub = AtomicBool::new(false);

            let gatt_events_fut = async {
                loop {
                    match gatt_conn.next().await {
                        GattConnectionEvent::Disconnected { .. } => break,
                        GattConnectionEvent::RequestConnectionParams(req) => {
                            let _ = req.accept(None, &stack).await;
                        }
                        GattConnectionEvent::Gatt { event } => match event {
                            GattEvent::Write(write_ev) => {
                                let handle = write_ev.handle();
                                if handle == mob_rx_handle || handle == nus_rx_handle {
                                    #[cfg(feature = "ble-encrypted")]
                                    if !is_link_encrypted(&gatt_conn) {
                                        if let Ok(reply) =
                                            write_ev.reject(AttErrorCode::INSUFFICIENT_ENCRYPTION)
                                        {
                                            reply.send().await;
                                        }
                                        continue;
                                    }
                                    write_ev.with_data(|_offset, data| {
                                        let decoder = if handle == mob_rx_handle {
                                            &mut mob_decoder
                                        } else {
                                            &mut nus_decoder
                                        };
                                        // Reject SetUartBaud over BLE so wireless clients cannot break USB UART.
                                        feed_kiss_bytes(decoder, data, true);
                                    });
                                    if let Ok(reply) = write_ev.accept_unprocessed() {
                                        reply.send().await;
                                    }
                                } else if Some(handle) == mob_tx_cccd_handle
                                    || Some(handle) == nus_tx_cccd_handle
                                {
                                    #[cfg(feature = "ble-encrypted")]
                                    if !is_link_encrypted(&gatt_conn) {
                                        if let Ok(reply) =
                                            write_ev.reject(AttErrorCode::INSUFFICIENT_ENCRYPTION)
                                        {
                                            reply.send().await;
                                        }
                                        continue;
                                    }
                                    let is_mob = Some(handle) == mob_tx_cccd_handle;
                                    let cccd_val = write_ev.with_data(|offset, data| {
                                        (offset == 0 && data.len() == 2)
                                            .then(|| u16::from_le_bytes([data[0], data[1]]))
                                    });
                                    if let Ok(reply) = write_ev.accept() {
                                        if let Some(val) = cccd_val {
                                            let en = (val & 0x0001) != 0;
                                            if is_mob {
                                                mob_sub.store(en, Ordering::Relaxed);
                                            } else {
                                                nus_sub.store(en, Ordering::Relaxed);
                                            }
                                            sync_ble_subscribed(&mob_sub, &nus_sub);
                                        }
                                        reply.send().await;
                                    }
                                } else if let Ok(reply) = write_ev.accept() {
                                    reply.send().await;
                                }
                            }
                            other => {
                                if let Ok(reply) = other.accept() {
                                    reply.send().await;
                                }
                            }
                        },
                        _ => {}
                    }
                }
            };

            let ble_tx_fut = async {
                loop {
                    let frame = BLE_TX_QUEUE.receive().await;
                    #[cfg(feature = "ble-encrypted")]
                    if !is_link_encrypted(&gatt_conn) {
                        continue;
                    }
                    let mut send_mob = mob_sub.load(Ordering::Relaxed);
                    let mut send_nus = nus_sub.load(Ordering::Relaxed);
                    if !send_mob && !send_nus {
                        continue;
                    }
                    let Some(enc_len) = encode_kiss_frame(&frame.data[..frame.len], &mut encoded)
                    else {
                        continue;
                    };
                    let chunk_len = usize::from(gatt_conn.raw().att_mtu())
                        .saturating_sub(3)
                        .clamp(1, GATT_BUF_LEN);
                    for chunk in encoded[..enc_len].chunks(chunk_len) {
                        // Drop only the remainder of the current frame on transient notify_raw
                        // errors (e.g. packet-pool OOM) so clients stay subscribed.
                        if send_mob
                            && server
                                .mobilinkd
                                .tx
                                .notify_raw(&gatt_conn, chunk, false)
                                .await
                                .is_err()
                        {
                            send_mob = false;
                        }
                        if send_nus
                            && server
                                .nus
                                .tx
                                .notify_raw(&gatt_conn, chunk, false)
                                .await
                                .is_err()
                        {
                            send_nus = false;
                        }
                        if !send_mob && !send_nus {
                            break;
                        }
                    }
                }
            };

            select(gatt_events_fut, ble_tx_fut).await;
            BLE_SUBSCRIBED.store(false, Ordering::Relaxed);
            drain_ble_tx_queue();
        }
    };

    join(runner_fut, peripheral_fut).await;
}
