#!/usr/bin/env bash
set -euo pipefail

# Installer / updater for ESP32 / ESP32-S3 / ESP32-C5 Rust toolchain (no root required).
# Installs/verifies rustup, RISC-V target, espup, the 'esp' Xtensa Rust toolchain, and espflash.

version_lt() {
    # Returns 0 if $1 < $2 using semantic version sorting.
    [[ "$1" != "$2" && "$(printf '%s\n%s\n' "$1" "$2" | sort -V | head -n1)" == "$1" ]]
}

extract_semver() {
    echo "$1" | grep -oE '[0-9]+\.[0-9]+\.[0-9]+' | head -n1 || true
}

echo "==> Checking Rust / rustup..."
if ! command -v rustup >/dev/null 2>&1; then
    echo "rustup not found. Installing rustup..."
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
    # shellcheck source=/dev/null
    source "$HOME/.cargo/env"
fi

echo "==> Checking default rustc version (nightly >= 1.95.0 for ESP32-C5 build-std)..."
HOST_RUST_RAW="$(rustc --version 2>/dev/null || true)"
HOST_RUST_VER="$(extract_semver "$HOST_RUST_RAW")"
if ! grep 'nightly' <<<"$HOST_RUST_RAW" >/dev/null; then
    echo "WARNING: Default rustc (${HOST_RUST_RAW:-unknown}) is not nightly."
    echo "esp-pdu-firmware uses [unstable] build-std = [\"alloc\", \"core\"], which requires nightly >= 1.95.0."
    echo "Consider running: rustup toolchain install nightly && rustup override set nightly"
elif [[ -z "$HOST_RUST_VER" ]] || version_lt "$HOST_RUST_VER" "1.95.0"; then
    echo "WARNING: Default rustc (${HOST_RUST_VER:-unknown}) is older than 1.95.0 (required for esp-hal 1.2.3 / ESP32-C5)."
    echo "Consider running: rustup update nightly"
else
    echo "Found default nightly rustc: $HOST_RUST_VER"
fi

echo "==> Checking RISC-V target and rust-src component (ESP32-C5)..."
INSTALLED_TARGETS="$(rustup target list --installed)"
if ! grep -x 'riscv32imac-unknown-none-elf' <<<"$INSTALLED_TARGETS" >/dev/null; then
    echo "Installing riscv32imac-unknown-none-elf target..."
    rustup target add riscv32imac-unknown-none-elf
else
    echo "Found riscv32imac-unknown-none-elf target."
fi
INSTALLED_COMPONENTS="$(rustup component list --installed)"
if ! grep -E '^rust-src([[:space:]-]|$)' <<<"$INSTALLED_COMPONENTS" >/dev/null; then
    echo "Installing rust-src component (required for build-std)..."
    rustup component add rust-src
else
    echo "Found rust-src component."
fi

echo "==> Checking espup..."
if ! command -v espup >/dev/null 2>&1 || ! espup --version >/dev/null 2>&1; then
    echo "Installing espup from source (native CPU)..."
    RUSTFLAGS="-C target-cpu=native" cargo install espup --locked --force
fi

echo "==> Checking Xtensa 'esp' toolchain (>= 1.95.0)..."
INSTALLED_TOOLCHAINS="$(rustup toolchain list)"
if ! grep -E '^esp([[:space:]]|$)' <<<"$INSTALLED_TOOLCHAINS" >/dev/null; then
    echo "Installing 'esp' toolchain (1.95.0.0) via espup..."
    espup install --toolchain-version 1.95.0.0
else
    ESP_RAW="$(rustc +esp --version 2>/dev/null || true)"
    ESP_VER="$(extract_semver "$ESP_RAW")"
    echo "Found Xtensa 'esp' toolchain: ${ESP_RAW:-unknown}"
    # esp-hal 1.2.3 / esp-radio 1.0.0-beta.1 require Rust >= 1.95.0 (edition 2024 + MSRV).
    if [[ -z "$ESP_VER" ]] || version_lt "$ESP_VER" "1.95.0"; then
        echo "Installed 'esp' toolchain (${ESP_VER:-unknown}) is older than 1.95.0. Installing 1.95.0.0 via espup..."
        espup install --toolchain-version 1.95.0.0
    fi
fi

if [[ -f "$HOME/export-esp.sh" ]]; then
    set +u
    # shellcheck source=/dev/null
    source "$HOME/export-esp.sh"
    set -u
fi

echo "==> Checking espflash (>= 4.7.0)..."
NEEDS_ESPFLASH=0
if ! command -v espflash >/dev/null 2>&1; then
    NEEDS_ESPFLASH=1
elif ! EF_RAW="$(espflash --version 2>/dev/null)"; then
    echo "Existing espflash binary failed to run (e.g., unsupported CPU instructions). Rebuilding from source..."
    NEEDS_ESPFLASH=1
else
    EF_VER="$(extract_semver "$EF_RAW")"
    if [[ -z "$EF_VER" ]] || version_lt "$EF_VER" "4.7.0"; then
        echo "Existing espflash (${EF_RAW:-unknown}) is older than 4.7.0. Upgrading to 4.7.0..."
        NEEDS_ESPFLASH=1
    fi
fi

if [[ "$NEEDS_ESPFLASH" -eq 1 ]]; then
    # Use espflash 4.7.0 for esp-hal 1.2.3 (esp-bootloader-esp-idf app descriptor) and ESP32-C5 support.
    echo "Installing espflash 4.7.0 from source (native CPU)..."
    RUSTFLAGS="-C target-cpu=native" cargo install espflash --version 4.7.0 --locked --force
else
    echo "espflash is working: $(espflash --version)"
fi

echo "==> Checking serial port permissions..."
USER_GROUPS="$(groups)"
if grep -E '\b(dialout|uucp)\b' <<<"$USER_GROUPS" >/dev/null; then
    echo "User is in dialout/uucp group."
else
    echo "WARNING: Your user is not in 'dialout' or 'uucp'."
    echo "Ask an administrator to run: sudo usermod -aG dialout $USER"
fi

echo ""
echo "Done! Before building or flashing firmware, run:"
echo "  source \$HOME/export-esp.sh"
