#!/usr/bin/env python3
"""Assemble the static GitHub Pages site for sdr-pdu.

Copies static assets from --site-dir into --out-dir, fetches tagged v*
releases from GitHub Releases API, downloads merged ESP32 / ESP32-S3 / ESP32-C5
firmware binaries so esp-web-tools can flash them same-origin without CORS
issues, and generates per-version (and per-ESP32-C5-variant) manifest.json files
plus firmware/versions.json.
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import os
import shutil
import sys
import urllib.error
import urllib.request
from pathlib import Path

# Deterministic board and firmware variant order matching .github/workflows/ci.yml.
# Each concrete firmware binary gets its own single-chip esp-web-tools manifest so
# the flasher refuses to write an image onto a mismatched ESP32 chip.
BOARD_SPECS: list[dict] = [
    {
        "id": "esp32",
        "chip": "ESP32",
        "label": "ESP32 (ESP-WROOM-32) — 2.4 GHz",
        "variants": [
            {
                "id": "2g",
                "asset": "esp-pdu-firmware-esp32.bin",
                "manifest": "manifest-esp32.json",
                "manifest_name": "esp-pdu-firmware (ESP32, 2.4 GHz)",
                "label": "2.4 GHz (USB KISS)",
                "summary": "2.4 GHz (ch 1–6, 2412–2437 MHz) · USB KISS · FR default",
                "band": "2g",
                "ble": False,
            }
        ],
    },
    {
        "id": "esp32s3",
        "chip": "ESP32-S3",
        "label": "ESP32-S3 (Heltec WiFi Kit 32 V3.1) — 2.4 GHz",
        "variants": [
            {
                "id": "2g",
                "asset": "esp-pdu-firmware-esp32s3.bin",
                "manifest": "manifest-esp32s3.json",
                "manifest_name": "esp-pdu-firmware (ESP32-S3, 2.4 GHz)",
                "label": "2.4 GHz (USB KISS)",
                "summary": "2.4 GHz (ch 1–6, 2412–2437 MHz) · USB KISS · FR default",
                "band": "2g",
                "ble": False,
            }
        ],
    },
    {
        "id": "esp32c5",
        "chip": "ESP32-C5",
        "label": "ESP32-C5",
        "variants": [
            {
                "id": "5g-ble",
                "asset": "esp-pdu-firmware-esp32c5-5g-ble.bin",
                "manifest": "manifest-esp32c5-5g-ble.json",
                "manifest_name": "esp-pdu-firmware (ESP32-C5, 5.6 GHz + BLE KISS)",
                "label": "5.6 GHz + BLE KISS (Mobilinkd / NUS)",
                "summary": "5.6 GHz non-DFS (ch 149–165, 5745–5825 MHz) · USB + BLE KISS (Mobilinkd / NUS) · FR default",
                "band": "5g",
                "ble": True,
            },
            {
                "id": "5g",
                "asset": "esp-pdu-firmware-esp32c5-5g.bin",
                "manifest": "manifest-esp32c5-5g.json",
                "manifest_name": "esp-pdu-firmware (ESP32-C5, 5.6 GHz)",
                "label": "5.6 GHz (USB KISS only)",
                "summary": "5.6 GHz non-DFS (ch 149–165, 5745–5825 MHz) · USB KISS · FR default",
                "band": "5g",
                "ble": False,
            },
            {
                "id": "2g-ble",
                "asset": "esp-pdu-firmware-esp32c5-2g-ble.bin",
                "manifest": "manifest-esp32c5-2g-ble.json",
                "manifest_name": "esp-pdu-firmware (ESP32-C5, 2.4 GHz + BLE KISS)",
                "label": "2.4 GHz + BLE KISS (Mobilinkd / NUS)",
                "summary": "2.4 GHz (ch 1–6, 2412–2437 MHz) · USB + BLE KISS (Mobilinkd / NUS) · FR default",
                "band": "2g",
                "ble": True,
            },
            {
                "id": "2g",
                "asset": "esp-pdu-firmware-esp32c5-2g.bin",
                "manifest": "manifest-esp32c5-2g.json",
                "manifest_name": "esp-pdu-firmware (ESP32-C5, 2.4 GHz)",
                "label": "2.4 GHz (USB KISS only)",
                "summary": "2.4 GHz (ch 1–6, 2412–2437 MHz) · USB KISS · FR default",
                "band": "2g",
                "ble": False,
            },
        ],
    },
]


def format_board_label(board_spec: dict, matched_variants: list[dict]) -> str:
    if board_spec["id"] != "esp32c5":
        return board_spec["label"]
    bands = {v["band"] for v in matched_variants}
    if bands == {"2g", "5g"}:
        return "ESP32-C5 — 2.4 / 5.6 GHz"
    if bands == {"5g"}:
        return "ESP32-C5 — 5.6 GHz"
    if bands == {"2g"}:
        return "ESP32-C5 — 2.4 GHz"
    return board_spec["label"]


def github_headers() -> dict[str, str]:
    headers = {
        "Accept": "application/vnd.github+json",
        "User-Agent": "sdr-pdu-pages-builder",
    }
    token = os.environ.get("GITHUB_TOKEN", "").strip()
    if token:
        headers["Authorization"] = f"Bearer {token}"
    return headers


def fetch_json(url: str) -> object:
    req = urllib.request.Request(url, headers=github_headers())
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read().decode("utf-8"))


def download_file(url: str, dest: Path) -> None:
    req = urllib.request.Request(
        url,
        headers={"User-Agent": "sdr-pdu-pages-builder"},
    )
    with urllib.request.urlopen(req, timeout=60) as resp, dest.open("wb") as out:
        shutil.copyfileobj(resp, out)
    if not dest.exists() or dest.stat().st_size == 0:
        raise RuntimeError(f"Downloaded file is empty: {dest}")


def fetch_all_releases(repo: str) -> list[dict]:
    releases: list[dict] = []
    page = 1
    while True:
        url = f"https://api.github.com/repos/{repo}/releases?per_page=100&page={page}"
        batch = fetch_json(url)
        if not isinstance(batch, list):
            raise RuntimeError(f"Unexpected GitHub API response: {type(batch)}")
        releases.extend(batch)
        if len(batch) < 100:
            break
        page += 1
    return releases


def is_safe_tag(tag: str) -> bool:
    return bool(tag) and "/" not in tag and "\\" not in tag and ".." not in tag


def build_site(
    site_dir: Path,
    out_dir: Path,
    repo: str,
    max_releases: int,
    no_network: bool,
) -> None:
    if not site_dir.is_dir():
        raise FileNotFoundError(f"Site directory not found: {site_dir}")

    if out_dir.exists():
        shutil.rmtree(out_dir)

    shutil.copytree(site_dir, out_dir)
    (out_dir / ".nojekyll").write_text("", encoding="utf-8")

    firmware_dir = out_dir / "firmware"
    firmware_dir.mkdir(parents=True, exist_ok=True)

    generated_at = dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    versions: list[dict] = []

    if not no_network:
        releases = fetch_all_releases(repo)
        for release in releases:
            if release.get("draft"):
                continue

            tag = str(release.get("tag_name", "")).strip()
            if not tag.startswith("v") or not is_safe_tag(tag):
                continue

            assets_by_name = {
                a.get("name"): a
                for a in release.get("assets", [])
                if isinstance(a, dict) and a.get("name")
            }

            boards: list[dict] = []
            chips: list[str] = []
            legacy_builds: list[dict] = []
            tag_dir = firmware_dir / tag

            for board_spec in BOARD_SPECS:
                matched_variants: list[tuple[dict, str]] = []
                for variant_spec in board_spec["variants"]:
                    asset = assets_by_name.get(variant_spec["asset"])
                    if asset and asset.get("browser_download_url"):
                        matched_variants.append((variant_spec, asset["browser_download_url"]))

                if not matched_variants:
                    continue

                tag_dir.mkdir(parents=True, exist_ok=True)
                chip_family = board_spec["chip"]
                board_variants: list[dict] = []
                for variant_spec, download_url in matched_variants:
                    asset_name = variant_spec["asset"]
                    print(f"Downloading {tag}/{asset_name}...")
                    download_file(download_url, tag_dir / asset_name)

                    build_entry = {
                        "chipFamily": chip_family,
                        # ci.yml uses `espflash save-image --merge`, so offset is 0.
                        "parts": [{"path": asset_name, "offset": 0}],
                    }
                    single_manifest = {
                        "name": variant_spec["manifest_name"],
                        "version": tag,
                        "new_install_prompt_erase": True,
                        "builds": [build_entry],
                    }
                    manifest_name = variant_spec["manifest"]
                    (tag_dir / manifest_name).write_text(
                        json.dumps(single_manifest, indent=2) + "\n",
                        encoding="utf-8",
                    )
                    if not board_variants:
                        legacy_builds.append(build_entry)

                    board_variants.append(
                        {
                            "id": variant_spec["id"],
                            "label": variant_spec["label"],
                            "summary": variant_spec["summary"],
                            "band": variant_spec["band"],
                            "ble": variant_spec["ble"],
                            "manifest": f"./firmware/{tag}/{manifest_name}",
                        }
                    )

                boards.append(
                    {
                        "id": board_spec["id"],
                        "chip": chip_family,
                        "label": format_board_label(
                            board_spec, [v for v, _ in matched_variants]
                        ),
                        "variants": board_variants,
                    }
                )
                chips.append(chip_family)

            if not boards:
                continue

            # Keep a combined manifest.json with the default build per chip for any direct links.
            legacy_manifest = {
                "name": "esp-pdu-firmware",
                "version": tag,
                "new_install_prompt_erase": True,
                "builds": legacy_builds,
            }
            (tag_dir / "manifest.json").write_text(
                json.dumps(legacy_manifest, indent=2) + "\n",
                encoding="utf-8",
            )

            versions.append(
                {
                    "tag": tag,
                    "name": release.get("name") or tag,
                    "published_at": release.get("published_at") or "",
                    "html_url": release.get("html_url") or "",
                    "manifest": f"./firmware/{tag}/manifest.json",
                    "chips": chips,
                    "boards": boards,
                }
            )

            if max_releases > 0 and len(versions) >= max_releases:
                break

    index_payload = {
        "generated_at": generated_at,
        "latest": versions[0]["tag"] if versions else None,
        "versions": versions,
    }
    (firmware_dir / "versions.json").write_text(
        json.dumps(index_payload, indent=2) + "\n",
        encoding="utf-8",
    )
    print(f"Built {out_dir} with {len(versions)} firmware release(s).")


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Build sdr-pdu GitHub Pages site")
    parser.add_argument("--site-dir", default="site", type=Path)
    parser.add_argument("--out-dir", default="_site", type=Path)
    parser.add_argument("--repo", default="loic-fejoz/sdr-pdu")
    parser.add_argument("--max-releases", default=0, type=int)
    parser.add_argument("--no-network", action="store_true")
    return parser.parse_args(argv)


def main(argv: list[str]) -> int:
    args = parse_args(argv)
    try:
        build_site(
            site_dir=args.site_dir,
            out_dir=args.out_dir,
            repo=args.repo,
            max_releases=args.max_releases,
            no_network=args.no_network,
        )
    except (urllib.error.URLError, RuntimeError, FileNotFoundError) as exc:
        print(f"Error: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
