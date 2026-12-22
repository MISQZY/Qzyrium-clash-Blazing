"""Shared constants and helpers for Qzyrium release and build scripts."""

from __future__ import annotations

import json
import re
import urllib.parse
from pathlib import Path
from typing import Any

SCRIPTS_DIR = Path(__file__).resolve().parent
ROOT = SCRIPTS_DIR.parent
RESOURCES_LOCK_PATH = SCRIPTS_DIR / "resources.lock.json"

MAX_DECOMPRESSED_BYTES = 200 * 1024 * 1024

_REPO_PART_RE = re.compile(r"^[A-Za-z0-9_](?:[A-Za-z0-9._-]{0,98}[A-Za-z0-9_-])?$")
_PREFIX_RE = re.compile(r"^[A-Za-z0-9_](?:[A-Za-z0-9._-]{0,62}[A-Za-z0-9_-])?$")
_TAG_RE = re.compile(r"^[A-Za-z0-9_+](?:[A-Za-z0-9._+-]{0,94}[A-Za-z0-9_+-])?$")
_GO_LEGACY_RE = re.compile(r"-go1\d", re.IGNORECASE)
_HEX64_RE = re.compile(r"^[0-9a-fA-F]{64}$")


def load_resources_lock(lock_path: Path = RESOURCES_LOCK_PATH) -> dict[str, Any]:
    return json.loads(lock_path.read_text(encoding="utf-8"))


def load_geodata_lock(
    lock: dict[str, Any] | None = None,
    lock_path: Path = RESOURCES_LOCK_PATH,
) -> list[dict[str, str]]:
    data = lock if lock is not None else load_resources_lock(lock_path)
    return data["geodata"]["files"]


def load_hev_tunnel_spec(
    lock: dict[str, Any] | None = None,
    lock_path: Path = RESOURCES_LOCK_PATH,
) -> tuple[str, str, str]:
    data = lock if lock is not None else load_resources_lock(lock_path)
    cfg = data.get("hev_socks5_tunnel") or {}
    repo = str(cfg.get("repo") or "heiher/hev-socks5-tunnel").strip()
    tag = str(cfg.get("tag") or "latest").strip()
    sha256 = str(cfg.get("sha256") or "").strip().lower()
    validate_core_spec(repo, "hev-socks5-tunnel", tag)
    if sha256 and not _HEX64_RE.match(sha256):
        raise ValueError(f"Invalid hev_socks5_tunnel sha256 pin: {sha256!r}")
    return repo, tag, sha256


def load_core_commit_pin(
    preset: str | None = None,
    lock: dict[str, Any] | None = None,
    lock_path: Path = RESOURCES_LOCK_PATH,
) -> str:
    data = lock if lock is not None else load_resources_lock(lock_path)
    cfg = dict(data.get("core") or {})
    presets = cfg.get("presets") or {}
    if preset and preset in presets:
        cfg.update(presets[preset])
    pin = str(cfg.get("commit") or "").strip().lower()
    if pin and not re.match(r"^[0-9a-f]{40}$", pin):
        raise ValueError(f"Invalid core commit pin (expected 40-char SHA): {pin!r}")
    return pin


def validate_core_spec(repo: str, prefix: str, tag: str) -> None:
    parts = repo.split("/")
    if len(parts) != 2 or not all(_REPO_PART_RE.match(p) and ".." not in p for p in parts):
        raise ValueError(f"Invalid GitHub repository {repo!r} (expected 'owner/repo')")
    if not _PREFIX_RE.match(prefix) or ".." in prefix:
        raise ValueError(f"Invalid core asset prefix {prefix!r}")
    if tag and tag.lower() != "latest" and (not _TAG_RE.match(tag) or ".." in tag):
        raise ValueError(f"Invalid core release tag {tag!r}")


def load_core_spec(
    preset: str | None = None,
    repo: str | None = None,
    prefix: str | None = None,
    tag: str | None = None,
    lock: dict[str, Any] | None = None,
    lock_path: Path = RESOURCES_LOCK_PATH,
) -> tuple[str, str, str]:
    data = lock if lock is not None else load_resources_lock(lock_path)
    cfg = dict(data.get("core") or {})
    presets = cfg.get("presets") or {}
    if preset:
        if preset not in presets:
            raise ValueError(
                f"Unknown core preset {preset!r} (available: {', '.join(sorted(presets))})"
            )
        cfg.update(presets[preset])
    base_repo = (cfg.get("repo") or "MetaCubeX/mihomo").strip()
    resolved_repo = (repo or base_repo).strip()
    if prefix:
        resolved_prefix = prefix.strip()
    elif repo and resolved_repo.lower() != base_repo.lower():
        resolved_prefix = resolved_repo.split("/")[-1].lower()
    else:
        resolved_prefix = (cfg.get("asset_prefix") or resolved_repo.split("/")[-1].lower()).strip()
    resolved_tag = (tag or cfg.get("tag") or "latest").strip()
    validate_core_spec(resolved_repo, resolved_prefix, resolved_tag)
    return resolved_repo, resolved_prefix, resolved_tag


def is_official_repo_download_url(url: str, repo: str) -> bool:
    parsed = urllib.parse.urlparse(url)
    return (
        parsed.scheme == "https"
        and (parsed.hostname or "").lower() == "github.com"
        and parsed.path.lower().startswith(f"/{repo.lower()}/releases/download/")
    )


def is_checksums_asset_name(name: str | None) -> bool:
    lower = (name or "").lower()
    return lower == "checksums.txt" or lower.startswith("sha256sums")


def parse_checksums_file(text: str) -> dict[str, str]:
    checksums: dict[str, str] = {}
    for line in text.splitlines():
        parts = line.strip().split()
        if len(parts) >= 2 and _HEX64_RE.match(parts[0]):
            fname = parts[-1].lstrip("*").removeprefix("./")
            checksums[fname.lower()] = parts[0].lower()
    return checksums


def github_release_endpoint(repo: str, tag: str) -> str:
    if not tag or tag.lower() == "latest":
        return f"https://api.github.com/repos/{repo}/releases/latest"
    encoded_tag = urllib.parse.quote(tag, safe="")
    return f"https://api.github.com/repos/{repo}/releases/tags/{encoded_tag}"
