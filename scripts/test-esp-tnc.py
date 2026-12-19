#!/usr/bin/env python3
"""Hardware test helper for ESP32 / ESP32-S3 / ESP32-C5 ESP-NOW KISS TNCs.

Uses only the Python standard library. Supports direct serial KISS probes and
end-to-end tests through `esp-pdu-tnc` (TCP KISS + Hamlib rigctld CAT).
"""

from __future__ import annotations

import argparse
from contextlib import contextmanager
import fcntl
import os
import select
import socket
import struct
import subprocess
import sys
import tempfile
import termios
import time
from typing import Callable, Dict, Iterator, List, Optional, Tuple

FEND = 0xC0
FESC = 0xDB
TFEND = 0xDC
TFESC = 0xDD

TIOCM_DTR = 0x002
TIOCM_RTS = 0x004
TIOCMGET = 0x5415
TIOCMSET = 0x5418

AMATEUR_5G_CHANNELS = [149, 153, 157, 161, 165]

RATES: Dict[int, str] = {
    0x00: "1m",
    0x01: "2m",
    0x02: "5.5m",
    0x03: "11m",
    0x04: "6m",
    0x05: "9m",
    0x06: "12m",
    0x07: "18m",
    0x08: "24m",
    0x09: "36m",
    0x0A: "48m",
    0x0B: "54m",
    0x10: "mcs0",
    0x11: "mcs1",
    0x12: "mcs2",
    0x13: "mcs3",
    0x14: "mcs4",
    0x15: "mcs5",
    0x16: "mcs6",
    0x17: "mcs7",
    0x20: "lr-512k",
    0x21: "lr-250k",
}

INVALID_5G_RATES = {0x00, 0x01, 0x02, 0x03, 0x20, 0x21}
MAX_KISS_DECODE_LEN = 256


def kiss_encode(frame: bytes) -> bytes:
    """Encode a raw KISS frame (command byte + payload) with FEND/FESC escaping."""
    out = bytearray([FEND])
    for b in frame:
        if b == FEND:
            out.extend((FESC, TFEND))
        elif b == FESC:
            out.extend((FESC, TFESC))
        else:
            out.append(b)
    out.append(FEND)
    return bytes(out)


class KissDecoder:
    """Incremental KISS byte-stream decoder with bounded frame length."""

    def __init__(self, max_len: int = MAX_KISS_DECODE_LEN) -> None:
        self.max_len = max_len
        self.buf = bytearray()
        self.in_frame = False
        self.esc = False

    def feed(self, data: bytes) -> List[bytes]:
        frames: List[bytes] = []
        for b in data:
            if b == FEND:
                if self.in_frame and self.buf:
                    frames.append(bytes(self.buf))
                self.buf.clear()
                self.in_frame = True
                self.esc = False
                continue
            if not self.in_frame:
                continue
            if self.esc:
                self.esc = False
                if b == TFEND:
                    decoded = FEND
                elif b == TFESC:
                    decoded = FESC
                else:
                    decoded = b
            elif b == FESC:
                self.esc = True
                continue
            else:
                decoded = b

            if len(self.buf) < self.max_len:
                self.buf.append(decoded)
            else:
                self.buf.clear()
                self.in_frame = False
                self.esc = False
        return frames


def parse_status(frame: bytes) -> Optional[dict]:
    if len(frame) >= 14 and frame[0] == 0x06 and frame[1] == 0x85:
        p = frame[1:]
        rx_c, tx_c = struct.unpack(">II", p[4:12])
        rssi = struct.unpack("b", p[12:13])[0]
        mac = ":".join(f"{b:02x}" for b in p[13:19]) if len(p) >= 19 else ""
        return {
            "ch": p[1],
            "pwr": p[2],
            "rate": p[3],
            "rx": rx_c,
            "tx": tx_c,
            "rssi": rssi,
            "mac": mac,
        }
    return None


def last_status(frames: List[bytes]) -> Optional[dict]:
    for frame in reversed(frames):
        st = parse_status(frame)
        if st is not None:
            return st
    return None


def find_payload_with_rssi(frames: List[bytes], expected: bytes) -> Tuple[bool, Optional[int]]:
    prev_status: Optional[dict] = None
    for frame in frames:
        st = parse_status(frame)
        if st is not None:
            prev_status = st
        elif frame == expected:
            return True, (prev_status["rssi"] if prev_status is not None else None)
    return False, None


def fmt_frame(frame: bytes) -> str:
    if not frame:
        return "<empty>"
    cmd = frame[0]
    p = frame[1:]
    if cmd == 0x00:
        return f"DATA({len(p)}B): {p!r}"
    status = parse_status(frame)
    if status is not None:
        return (
            f"STATUS ch={status['ch']} pwr={status['pwr'] / 4:.2f}dBm "
            f"rate={RATES.get(status['rate'], hex(status['rate']))} "
            f"rx={status['rx']} tx={status['tx']} rssi={status['rssi']} src={status['mac']}"
        )
    if cmd == 0x06 and len(p) >= 7 and p[0] == 0x88:
        mac = ":".join(f"{b:02x}" for b in p[1:7])
        return f"PEER_MAC {mac}"
    return f"RAW({cmd:#04x}): {p.hex()}"


def set_modem_lines(fd: int, dtr: bool, rts: bool) -> None:
    try:
        # Update DTR and RTS in separate ioctls (matching esp-pdu-tnc) so CH340
        # ESP32 auto-reset circuits stay in normal run mode.
        raw = fcntl.ioctl(fd, TIOCMGET, struct.pack("I", 0))
        bits = struct.unpack("I", raw)[0]
        bits = (bits | TIOCM_DTR) if dtr else (bits & ~TIOCM_DTR)
        fcntl.ioctl(fd, TIOCMSET, struct.pack("I", bits))
        raw = fcntl.ioctl(fd, TIOCMGET, struct.pack("I", 0))
        bits = struct.unpack("I", raw)[0]
        bits = (bits | TIOCM_RTS) if rts else (bits & ~TIOCM_RTS)
        fcntl.ioctl(fd, TIOCMSET, struct.pack("I", bits))
    except OSError:
        # Native USB Serial/JTAG or virtual PTYs may not support modem control ioctls.
        pass


def open_serial_raw(path: str, baud: int = 115200, reset_pulse: bool = False) -> int:
    spd = getattr(termios, f"B{baud}", None)
    if spd is None:
        raise ValueError(f"Unsupported baud rate: {baud}")
    fd = os.open(path, os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
    try:
        attrs = termios.tcgetattr(fd)
        attrs[0] = 0  # iflag
        attrs[1] = 0  # oflag
        attrs[2] = termios.CS8 | termios.CREAD | termios.CLOCAL
        attrs[3] = 0  # lflag
        attrs[4] = spd
        attrs[5] = spd
        attrs[6][termios.VMIN] = 0
        attrs[6][termios.VTIME] = 0
        termios.tcsetattr(fd, termios.TCSANOW, attrs)
        if reset_pulse:
            set_modem_lines(fd, False, True)
            time.sleep(0.1)
        set_modem_lines(fd, False, False)
    except Exception:
        close_serial_safe(fd)
        raise
    return fd


def close_serial_safe(fd: int) -> None:
    try:
        termios.tcflush(fd, termios.TCIFLUSH)
    except OSError:
        pass
    try:
        os.close(fd)
    except OSError:
        pass


def label_ports(ports: List[str]) -> List[Tuple[str, str]]:
    seen_real: set[str] = set()
    used_labels: Dict[str, int] = {}
    labeled: List[Tuple[str, str]] = []
    for p in ports:
        real = os.path.realpath(p)
        if real in seen_real:
            raise ValueError(f"Duplicate serial port specified: {p} (resolves to {real})")
        seen_real.add(real)
        base = os.path.basename(p)
        count = used_labels.get(base, 0) + 1
        used_labels[base] = count
        label = base if count == 1 else f"{base}#{count}"
        labeled.append((label, p))
    return labeled


@contextmanager
def open_ports_ctx(
    ports: List[Tuple[str, str]], baud: int
) -> Iterator[Tuple[Dict[str, int], Dict[str, KissDecoder]]]:
    fds: Dict[str, int] = {}
    decs: Dict[str, KissDecoder] = {}
    try:
        for name, path in ports:
            fds[name] = open_serial_raw(path, baud)
            decs[name] = KissDecoder()
        yield fds, decs
    finally:
        for fd in fds.values():
            close_serial_safe(fd)


def send_cmd(fd: int, frame: bytes, timeout: float = 1.0) -> None:
    encoded = kiss_encode(frame)
    offset = 0
    end = time.monotonic() + timeout
    while offset < len(encoded):
        remaining = end - time.monotonic()
        if remaining <= 0:
            raise TimeoutError(f"Timed out writing KISS frame ({offset}/{len(encoded)} bytes sent)")
        _, writable, _ = select.select([], [fd], [], remaining)
        if not writable:
            raise TimeoutError("Serial port not writable before timeout")
        try:
            written = os.write(fd, encoded[offset:])
            if written == 0:
                raise OSError("Short write of 0 bytes to serial port")
            offset += written
        except BlockingIOError:
            continue


def drain_kiss(
    source: object,
    read_fn: Callable[[], bytes],
    dec: KissDecoder,
    timeout: float = 0.5,
) -> List[bytes]:
    end = time.monotonic() + timeout
    out: List[bytes] = []
    while True:
        remaining = end - time.monotonic()
        if remaining <= 0:
            break
        readable, _, _ = select.select([source], [], [], remaining)
        if not readable:
            break
        try:
            data = read_fn()
        except (BlockingIOError, socket.timeout):
            continue
        if not data:
            break
        out.extend(dec.feed(data))
    return out


def drain_frames(fd: int, dec: KissDecoder, timeout: float = 0.5) -> List[bytes]:
    return drain_kiss(fd, lambda: os.read(fd, 4096), dec, timeout)


def recv_tcp_kiss(sock: socket.socket, dec: KissDecoder, timeout: float = 1.0) -> List[bytes]:
    return drain_kiss(sock, lambda: sock.recv(4096), dec, timeout)


def query_initial_statuses(fds: Dict[str, int], decs: Dict[str, KissDecoder]) -> None:
    for name in fds:
        drain_frames(fds[name], decs[name], 0.2)
        send_cmd(fds[name], bytes([0x06, 0x05]))
        fs = drain_frames(fds[name], decs[name], 0.4)
        print(f"  {name}: {[fmt_frame(f) for f in fs]}")


def cmd_status(args: argparse.Namespace) -> int:
    fd = open_serial_raw(args.port, args.baud, reset_pulse=args.reset)
    try:
        dec = KissDecoder()
        time.sleep(0.8 if args.reset else 0.2)
        boot = drain_frames(fd, dec, 0.4)
        send_cmd(fd, bytes([0x06, 0x05]))  # GetStatus
        send_cmd(fd, bytes([0x06, 0x08]))  # GetPeerMac
        frames = boot + drain_frames(fd, dec, 0.6)
        if not frames:
            print(f"{args.port}: no KISS response")
            return 1
        for f in frames:
            print(f"{args.port}: {fmt_frame(f)}")
        return 0
    finally:
        close_serial_safe(fd)


def run_broadcast_matrix(
    fds: Dict[str, int],
    decs: Dict[str, KissDecoder],
    ports: List[Tuple[str, str]],
    channel: int,
    rate_byte: int,
    label: str,
) -> bool:
    for name in fds:
        send_cmd(fds[name], bytes([0x06, 0x01, channel]))
        send_cmd(fds[name], bytes([0x06, 0x04, rate_byte]))
        send_cmd(fds[name], bytes([0x06, 0x03, 80]))
    time.sleep(0.3)

    all_ok = True
    print(f"\n=== {label} (ch={channel}, rate={RATES.get(rate_byte, hex(rate_byte))}) ===")
    for name in fds:
        st = last_status(drain_frames(fds[name], decs[name], 0.25))
        if st is None or st["ch"] != channel or st["rate"] != rate_byte:
            print(f"  Config verify FAILED on {name}: {st}")
            all_ok = False

    for tx_name, _ in ports:
        payload = f"PING-{label}-{tx_name}".encode("ascii", errors="replace")
        expected = bytes([0x00]) + payload
        send_cmd(fds[tx_name], expected)
        time.sleep(0.25)
        got: Dict[str, Optional[int]] = {}
        for rx_name, _ in ports:
            fs = drain_frames(fds[rx_name], decs[rx_name], 0.25)
            found, rssi = find_payload_with_rssi(fs, expected)
            if found:
                got[rx_name] = rssi
        expected_receivers = {name for name, _ in ports if name != tx_name}
        missing = sorted(expected_receivers - set(got))
        if missing:
            all_ok = False
        status = "PASS" if not missing else f"MISSING {missing}"
        print(f"  TX {tx_name:10s} -> {got} [{status}]")
    return all_ok


def cmd_ping_2g(args: argparse.Namespace) -> int:
    if len(args.ports) < 2:
        print("Error: provide at least 2 serial ports", file=sys.stderr)
        return 2
    ports = label_ports(args.ports)
    with open_ports_ctx(ports, args.baud) as (fds, decs):
        # Allow UART-bridged ESP32 boards time to finish booting after port open.
        time.sleep(1.5)
        print("=== Initial Status ===")
        query_initial_statuses(fds, decs)

        ok1 = run_broadcast_matrix(fds, decs, ports, channel=1, rate_byte=0x00, label="2G-1M")
        ok2 = run_broadcast_matrix(fds, decs, ports, channel=6, rate_byte=0x04, label="2G-6M")

        # Out-of-band 5 GHz channel must be ignored on band-2g builds.
        first = ports[0][0]
        send_cmd(fds[first], bytes([0x06, 0x01, 149]))
        oob_fs = drain_frames(fds[first], decs[first], 0.3)
        oob_status = last_status(oob_fs)
        oob_ok = oob_status is not None and oob_status["ch"] == 6
        print(f"\n=== Out-of-Band Rejection ({first}: SetChannel(149)) ===")
        print(f"  {[fmt_frame(f) for f in oob_fs]} [{'PASS' if oob_ok else 'FAIL'}]")
        return 0 if (ok1 and ok2 and oob_ok) else 1


def cmd_sweep_5g(args: argparse.Namespace) -> int:
    if len(args.ports) != 2:
        print("Error: sweep-5g requires exactly 2 serial ports", file=sys.stderr)
        return 2
    if not (1 <= args.min_channels <= len(AMATEUR_5G_CHANNELS)):
        print(
            f"Error: --min-channels must be between 1 and {len(AMATEUR_5G_CHANNELS)}",
            file=sys.stderr,
        )
        return 2
    ports = label_ports(args.ports)
    n1, n2 = ports[0][0], ports[1][0]
    with open_ports_ctx(ports, args.baud) as (fds, decs):
        # Allow boards time to finish booting if opening the port triggered a reset.
        time.sleep(1.5)
        print("=== Initial 5.6 GHz Status ===")
        query_initial_statuses(fds, decs)

        send_cmd(fds[n1], bytes([0x06, 0x05]))
        baseline = last_status(drain_frames(fds[n1], decs[n1], 0.3))
        base_ch = baseline["ch"] if baseline is not None else None
        base_rate = baseline["rate"] if baseline is not None else None

        print("\n=== Out-of-Band Rejection Check (band-5g) ===")
        oob_ok = True
        for label, cmd in [
            ("SetChannel(1)", bytes([0x06, 0x01, 1])),
            ("SetChannel(36)", bytes([0x06, 0x01, 36])),
            ("SetChannel(132)", bytes([0x06, 0x01, 132])),
            ("SetChannel(136)", bytes([0x06, 0x01, 136])),
            ("SetChannel(140)", bytes([0x06, 0x01, 140])),
            ("SetChannel(144)", bytes([0x06, 0x01, 144])),
            ("SetChannel(169)", bytes([0x06, 0x01, 169])),
            ("SetFreq(2412MHz)", bytes([0x06, 0x02]) + (2_412_000_000).to_bytes(8, "big")),
            ("SetFreq(5680MHz)", bytes([0x06, 0x02]) + (5_680_000_000).to_bytes(8, "big")),
            ("SetPhyRate(1m)", bytes([0x06, 0x04, 0x00])),
            ("SetPhyRate(lr-512k)", bytes([0x06, 0x04, 0x20])),
        ]:
            send_cmd(fds[n1], cmd)
            fs = drain_frames(fds[n1], decs[n1], 0.25)
            st = last_status(fs)
            rejected = (
                st is not None
                and st["ch"] in AMATEUR_5G_CHANNELS
                and st["rate"] not in INVALID_5G_RATES
                and (base_ch is None or st["ch"] == base_ch)
                and (base_rate is None or st["rate"] == base_rate)
            )
            if not rejected:
                oob_ok = False
            print(f"  {label:20s} -> {[fmt_frame(f) for f in fs]} [{'PASS' if rejected else 'FAIL'}]")

        print("\n=== 5.6 GHz 5 Legal Non-DFS Channels Sweep (149..=165, 6m) ===")
        for name in fds:
            send_cmd(fds[name], bytes([0x06, 0x04, 0x04]))  # ensure 6m
            send_cmd(fds[name], bytes([0x06, 0x03, 80]))    # ensure 20.00 dBm
        time.sleep(0.15)
        for name in fds:
            drain_frames(fds[name], decs[name], 0.15)
        passed_channels = 0
        for ch in AMATEUR_5G_CHANNELS:
            for name in fds:
                send_cmd(fds[name], bytes([0x06, 0x01, ch]))
            time.sleep(0.15)
            st_map: Dict[str, Optional[dict]] = {
                name: last_status(drain_frames(fds[name], decs[name], 0.2)) for name in fds
            }
            p12 = bytes([0x00]) + f"PING-5G-CH{ch}-1TO2".encode("ascii")
            p21 = bytes([0x00]) + f"PING-5G-CH{ch}-2TO1".encode("ascii")
            send_cmd(fds[n1], p12)
            time.sleep(0.2)
            rx2_fs = drain_frames(fds[n2], decs[n2], 0.25)
            drain_frames(fds[n1], decs[n1], 0.1)
            send_cmd(fds[n2], p21)
            time.sleep(0.2)
            rx1_fs = drain_frames(fds[n1], decs[n1], 0.25)
            ok12, r12 = find_payload_with_rssi(rx2_fs, p12)
            ok21, r21 = find_payload_with_rssi(rx1_fs, p21)
            ch1 = st_map[n1]["ch"] if st_map[n1] is not None else None
            ch2 = st_map[n2]["ch"] if st_map[n2] is not None else None
            if ch1 == ch and ch2 == ch and ok12 and ok21:
                passed_channels += 1
            print(
                f"  ch={ch} ({5000 + ch * 5} MHz) applied=({ch1},{ch2}) "
                f"1->2:{ok12} (rssi={r12}) 2->1:{ok21} (rssi={r21})"
            )

        # Test MCS0 bidirectionally on channel 149, verify rate applied, then restore 6m.
        for name in fds:
            send_cmd(fds[name], bytes([0x06, 0x01, 149]))
            send_cmd(fds[name], bytes([0x06, 0x04, 0x10]))  # mcs0
        time.sleep(0.2)
        mcs_applied = True
        for name in fds:
            st = last_status(drain_frames(fds[name], decs[name], 0.25))
            if st is None or st["ch"] != 149 or st["rate"] != 0x10:
                mcs_applied = False
        p_mcs12 = b"\x00PING-5G-MCS0-1TO2"
        p_mcs21 = b"\x00PING-5G-MCS0-2TO1"
        send_cmd(fds[n1], p_mcs12)
        time.sleep(0.2)
        mcs12, _ = find_payload_with_rssi(drain_frames(fds[n2], decs[n2], 0.3), p_mcs12)
        send_cmd(fds[n2], p_mcs21)
        time.sleep(0.2)
        mcs21, _ = find_payload_with_rssi(drain_frames(fds[n1], decs[n1], 0.3), p_mcs21)
        mcs_ok = mcs_applied and mcs12 and mcs21
        print(
            f"\n=== 5.6 GHz MCS0 ch=149 === applied={mcs_applied} 1->2:{mcs12} 2->1:{mcs21} "
            f"[{'PASS' if mcs_ok else 'FAIL'}]"
        )
        for name in fds:
            send_cmd(fds[name], bytes([0x06, 0x04, 0x04]))  # restore 6m
        for name in fds:
            drain_frames(fds[name], decs[name], 0.15)

        print(
            f"\nSummary: {passed_channels}/{len(AMATEUR_5G_CHANNELS)} channels bidirectional, "
            f"OOB={oob_ok}, MCS0={mcs_ok}"
        )
        return 0 if (oob_ok and mcs_ok and passed_channels >= args.min_channels) else 1


def query_cat(port: int, cmd: str) -> str:
    with socket.create_connection(("127.0.0.1", port), timeout=2.0) as sock:
        sock.settimeout(2.0)
        sock.sendall((cmd + "\n").encode("ascii"))
        buf = bytearray()
        while b"\n" not in buf and len(buf) < 1024:
            chunk = sock.recv(256)
            if not chunk:
                break
            buf.extend(chunk)
        return buf.decode("ascii", errors="replace").splitlines()[0].strip() if buf else ""


def is_int_str(value: str) -> bool:
    try:
        int(value)
        return True
    except ValueError:
        return False


def cmd_tnc_test(args: argparse.Namespace) -> int:
    if len(args.ports) != 2:
        print("Error: tnc-test requires exactly 2 serial ports", file=sys.stderr)
        return 2
    label_ports(args.ports)
    tnc_bin = args.tnc_bin
    if not os.path.isfile(tnc_bin):
        print(
            f"Error: esp-pdu-tnc binary not found at {tnc_bin}; "
            "build with `cargo build --release -p esp-pdu-tnc`",
            file=sys.stderr,
        )
        return 2

    configs = [
        (args.ports[0], 18001, 18002, 14532),
        (args.ports[1], 18011, 18012, 14542),
    ]
    procs: List[subprocess.Popen] = []
    err_files: List = []
    try:
        for port, kp, wp, cp in configs:
            err_f = tempfile.TemporaryFile(mode="w+b")
            err_files.append(err_f)
            procs.append(
                subprocess.Popen(
                    [
                        tnc_bin,
                        "--serial-port", port,
                        "--kiss-port", str(kp),
                        "--kiss-ws-port", str(wp),
                        "--cat-port", str(cp),
                        "-f", str(args.freq),
                    ],
                    stdout=subprocess.DEVNULL,
                    stderr=err_f,
                )
            )
        # Wait for both TCP KISS servers to bind (and abort early if a process exits).
        deadline = time.monotonic() + 5.0
        ready = [False, False]
        while time.monotonic() < deadline and not all(ready):
            for i, proc in enumerate(procs):
                if proc.poll() is not None:
                    print(
                        f"Error: esp-pdu-tnc #{i + 1} exited early (code={proc.returncode})",
                        file=sys.stderr,
                    )
                    err_files[i].seek(0)
                    print(err_files[i].read().decode("utf-8", errors="replace"), file=sys.stderr)
                    return 1
                if not ready[i]:
                    try:
                        with socket.create_connection(("127.0.0.1", configs[i][1]), timeout=0.2):
                            ready[i] = True
                    except OSError:
                        pass
            if not all(ready):
                time.sleep(0.1)
        if not all(ready):
            print("Error: timed out waiting for esp-pdu-tnc TCP KISS ports", file=sys.stderr)
            return 1
        # Allow serial connect + initial config push to settle.
        time.sleep(2.0)

        with (
            socket.create_connection(("127.0.0.1", configs[0][1]), timeout=3.0) as k1,
            socket.create_connection(("127.0.0.1", configs[1][1]), timeout=3.0) as k2,
        ):
            d1, d2 = KissDecoder(), KissDecoder()
            p12 = b"\x00TNC-1-TO-2"
            p21 = b"\x00TNC-2-TO-1"
            k1.sendall(kiss_encode(p12))
            rx2 = recv_tcp_kiss(k2, d2, timeout=1.0)
            k2.sendall(kiss_encode(p21))
            rx1 = recv_tcp_kiss(k1, d1, timeout=1.0)
            ok12, _ = find_payload_with_rssi(rx2, p12)
            ok21, _ = find_payload_with_rssi(rx1, p21)
            print(f"TNC 2 rx: {[fmt_frame(f) for f in rx2]} [{'PASS' if ok12 else 'FAIL'}]")
            print(f"TNC 1 rx: {[fmt_frame(f) for f in rx1]} [{'PASS' if ok21 else 'FAIL'}]")

            cat_ok = True
            for i, (_, _, _, cport) in enumerate(configs):
                freq = query_cat(cport, "f")
                rawstr = query_cat(cport, "l RAWSTR")
                strength = query_cat(cport, "l STRENGTH")
                ok = freq == str(args.freq) and is_int_str(rawstr) and is_int_str(strength)
                if not ok:
                    cat_ok = False
                print(
                    f"CAT TNC {i + 1}: f={freq} raw={rawstr} strength={strength} "
                    f"[{'PASS' if ok else 'FAIL'}]"
                )
            return 0 if (ok12 and ok21 and cat_ok) else 1
    finally:
        for proc in procs:
            proc.terminate()
        for proc in procs:
            try:
                proc.wait(timeout=3.0)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=2.0)
        for err_f in err_files:
            err_f.close()


def default_tnc_bin() -> str:
    env_dir = os.environ.get("CARGO_TARGET_DIR")
    candidates: List[str] = []
    if env_dir:
        candidates.append(os.path.join(env_dir, "release", "esp-pdu-tnc"))
    candidates.extend([
        os.path.join(os.getcwd(), "target", "release", "esp-pdu-tnc"),
        "/tmp/cargo-target/release/esp-pdu-tnc",
    ])
    for c in candidates:
        if os.path.isfile(c):
            return c
    return candidates[0]


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Test ESP32 / ESP32-S3 / ESP32-C5 ESP-NOW KISS TNC boards."
    )
    sub = parser.add_subparsers(dest="command", required=True)

    p_status = sub.add_parser("status", help="Query Status and PeerMac from one board")
    p_status.add_argument("--port", required=True, help="Serial device (e.g. /dev/ttyACM1)")
    p_status.add_argument("--baud", type=int, default=115200, help="Serial baud rate")
    p_status.add_argument(
        "--reset", action="store_true", help="Pulse RTS to reset UART-bridged ESP32"
    )
    p_status.set_defaults(func=cmd_status)

    p_2g = sub.add_parser("ping-2g", help="2.4 GHz broadcast matrix across 2+ boards")
    p_2g.add_argument("--ports", nargs="+", required=True, help="Serial devices")
    p_2g.add_argument("--baud", type=int, default=115200, help="Serial baud rate")
    p_2g.set_defaults(func=cmd_ping_2g)

    p_5g = sub.add_parser("sweep-5g", help="Sweep 5 legal non-DFS 5.6 GHz channels (149..=165) between 2 boards")
    p_5g.add_argument("--ports", nargs=2, required=True, help="Two serial devices")
    p_5g.add_argument("--baud", type=int, default=115200, help="Serial baud rate")
    p_5g.add_argument(
        "--min-channels",
        type=int,
        default=len(AMATEUR_5G_CHANNELS),
        help="Minimum bidirectional 5.6 GHz channels required to pass (default: all 5)",
    )
    p_5g.set_defaults(func=cmd_sweep_5g)

    p_tnc = sub.add_parser("tnc-test", help="End-to-end esp-pdu-tnc TCP KISS + CAT test")
    p_tnc.add_argument("--ports", nargs=2, required=True, help="Two serial devices")
    p_tnc.add_argument("--freq", type=int, default=2_412_000_000, help="Center frequency in Hz")
    p_tnc.add_argument("--tnc-bin", default=default_tnc_bin(), help="Path to esp-pdu-tnc binary")
    p_tnc.set_defaults(func=cmd_tnc_test)

    return parser


def main() -> int:
    parser = build_parser()
    args = parser.parse_args()
    try:
        return args.func(args)
    except (ValueError, OSError, TimeoutError) as exc:
        print(f"Error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
