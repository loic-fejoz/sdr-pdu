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

# Deterministic order for esp-web-tools manifest builds
BASE_FIRMWARE_ASSETS: list[tuple[str, str]] = [
    ("esp-pdu-firmware-esp32.bin", "ESP32"),
    ("esp-pdu-firmware-esp32s3.bin", "ESP32-S3"),
]

# ESP32-C5 variants (default first), matching .github/workflows/ci.yml artifact names
ESP32C5_VARIANTS: list[tuple[str, str, str]] = [
    (
        "5g-ble",
        "esp-pdu-firmware-esp32c5-5g-ble.bin",
        "5.6 GHz (ch 149-165) + BLE KISS (Mobilinkd & NUS)",
    ),
    (
        "5g",
        "esp-pdu-firmware-esp32c5-5g.bin",
        "5.6 GHz (ch 149-165, USB KISS only)",
    ),
    (
        "2g-ble",
        "esp-pdu-firmware-esp32c5-2g-ble.bin",
        "2.4 GHz (ch 1-6) + BLE KISS (Mobilinkd & NUS)",
    ),
    (
        "2g",
        "esp-pdu-firmware-esp32c5-2g.bin",
        "2.4 GHz (ch 1-6, USB KISS only)",
    ),
]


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

            matched_base: list[tuple[str, str, str]] = []
            for asset_name, chip_family in BASE_FIRMWARE_ASSETS:
                asset = assets_by_name.get(asset_name)
                if asset and asset.get("browser_download_url"):
                    matched_base.append((asset_name, chip_family, asset["browser_download_url"]))

            matched_c5: list[tuple[str, str, str, str]] = []
            for variant_id, asset_name, label in ESP32C5_VARIANTS:
                asset = assets_by_name.get(asset_name)
                if asset and asset.get("browser_download_url"):
                    matched_c5.append((variant_id, asset_name, label, asset["browser_download_url"]))

            if not matched_base and not matched_c5:
                continue

            tag_dir = firmware_dir / tag
            tag_dir.mkdir(parents=True, exist_ok=True)

            base_builds = []
            chips = []
            for asset_name, chip_family, download_url in matched_base:
                print(f"Downloading {tag}/{asset_name}...")
                download_file(download_url, tag_dir / asset_name)
                base_builds.append(
                    {
                        "chipFamily": chip_family,
                        # ci.yml uses `espflash save-image --merge`, so offset is 0.
                        "parts": [{"path": asset_name, "offset": 0}],
                    }
                )
                chips.append(chip_family)

            variants: list[dict[str, str]] = []
            if not matched_c5:
                manifest = {
                    "name": "esp-pdu-firmware",
                    "version": tag,
                    "new_install_prompt_erase": True,
                    "builds": base_builds,
                }
                (tag_dir / "manifest.json").write_text(
                    json.dumps(manifest, indent=2) + "\n",
                    encoding="utf-8",
                )
            else:
                default_manifest: dict | None = None
                for variant_id, asset_name, label, download_url in matched_c5:
                    print(f"Downloading {tag}/{asset_name}...")
                    download_file(download_url, tag_dir / asset_name)
                    variant_manifest = {
                        "name": "esp-pdu-firmware",
                        "version": tag,
                        "new_install_prompt_erase": True,
                        "builds": base_builds
                        + [
                            {
                                "chipFamily": "ESP32-C5",
                                # ci.yml uses `espflash save-image --merge`, so offset is 0.
                                "parts": [{"path": asset_name, "offset": 0}],
                            }
                        ],
                    }
                    manifest_name = f"manifest-{variant_id}.json"
                    (tag_dir / manifest_name).write_text(
                        json.dumps(variant_manifest, indent=2) + "\n",
                        encoding="utf-8",
                    )
                    if default_manifest is None:
                        default_manifest = variant_manifest
                    variants.append(
                        {
                            "id": variant_id,
                            "label": label,
                            "manifest": f"./firmware/{tag}/{manifest_name}",
                        }
                    )
                (tag_dir / "manifest.json").write_text(
                    json.dumps(default_manifest, indent=2) + "\n",
                    encoding="utf-8",
                )
                chips.append("ESP32-C5")

            versions.append(
                {
                    "tag": tag,
                    "name": release.get("name") or tag,
                    "published_at": release.get("published_at") or "",
                    "html_url": release.get("html_url") or "",
                    "manifest": f"./firmware/{tag}/manifest.json",
                    "chips": chips,
                    "variants": variants,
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
