#!/usr/bin/env python3
"""
Build script for Qzyrium Clash Android (Phone, Tablet & Android TV universal APK).

Steps:
1. Optionally fetches official Android Mihomo binaries (`libmihomo.so`),
   `hev-socks5-tunnel` (`libhev-socks5-tunnel.so`), and GeoIP/GeoSite databases (`--fetch-deps`).
2. Builds `crates/qzyrium-mobile` via `cargo-ndk` into `android/app/src/main/jniLibs/<abi>/libqzyrium_mobile.so`.
3. Copies bundled geodata (`country.mmdb`, `geoip.dat`, `geosite.dat`) into `android/app/src/main/assets/geo/`.
4. Invokes Gradle (`assembleDebug` or `assembleRelease`).
"""

from __future__ import annotations

import argparse
import gzip
import hashlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import urllib.parse
import urllib.request
import zipfile
from datetime import datetime, timezone
from pathlib import Path

_SCRIPTS_DIR = str(Path(__file__).resolve().parent)
if _SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, _SCRIPTS_DIR)

from _common import (
    MAX_DECOMPRESSED_BYTES,
    RESOURCES_LOCK_PATH,
    _GO_LEGACY_RE,
    github_release_endpoint,
    is_checksums_asset_name,
    is_official_repo_download_url,
    load_core_commit_pin,
    load_core_spec,
    load_geodata_lock,
    load_hev_tunnel_spec,
    parse_checksums_file,
    validate_core_spec,
)

ROOT = Path(__file__).resolve().parent.parent
ANDROID_DIR = ROOT / "android"
JNI_LIBS = ANDROID_DIR / "app" / "src" / "main" / "jniLibs"
GEO_ASSETS = ANDROID_DIR / "app" / "src" / "main" / "assets" / "geo"
DEFAULT_ABIS = ["arm64-v8a", "x86_64"]
USER_AGENT = "QzyriumClash-AndroidBuilder/1.0"


def _write_bytes_atomic(dest: Path, data: bytes, mode: int | None = None) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(prefix=f".{dest.name}.", suffix=".tmp", dir=str(dest.parent))
    tmp_path = Path(tmp_name)
    try:
        with os.fdopen(fd, "wb") as out:
            out.write(data)
            out.flush()
            os.fsync(out.fileno())
        if mode is not None:
            tmp_path.chmod(mode)
        os.replace(tmp_path, dest)
    except Exception:
        tmp_path.unlink(missing_ok=True)
        raise


def _file_contains_marker(path: Path, marker: bytes, chunk_size: int = 64 * 1024) -> bool:
    if not marker:
        return False
    overlap = len(marker) - 1
    tail = b""
    with path.open("rb") as stream:
        while True:
            chunk = stream.read(chunk_size)
            if not chunk:
                return False
            buf = tail + chunk
            if marker in buf:
                return True
            tail = buf[-overlap:] if overlap > 0 else b""


def _sha256_file(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest().lower()


class _HttpsOnlyRedirectHandler(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        resolved = urllib.parse.urljoin(req.full_url, newurl)
        if urllib.parse.urlparse(resolved).scheme != "https":
            raise RuntimeError(f"Refusing non-HTTPS redirect target: {resolved}")
        return super().redirect_request(req, fp, code, msg, headers, resolved)


_HTTPS_OPENER = urllib.request.build_opener(_HttpsOnlyRedirectHandler)


def run(cmd: list[str], cwd: Path = ROOT) -> None:
    print(f">>> {' '.join(cmd)}")
    subprocess.run(cmd, cwd=str(cwd), check=True)


def http_get_bytes(url: str, max_bytes: int = 120 * 1024 * 1024) -> bytes:
    parsed = urllib.parse.urlparse(url)
    if parsed.scheme != "https":
        raise RuntimeError(f"Refusing non-HTTPS URL: {url}")
    headers = {"User-Agent": USER_AGENT}
    token = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN")
    if token and parsed.hostname == "api.github.com":
        headers["Authorization"] = f"Bearer {token}"
    req = urllib.request.Request(url, headers=headers)
    with _HTTPS_OPENER.open(req, timeout=60) as resp:
        data = resp.read(max_bytes + 1)
        if len(data) > max_bytes:
            raise RuntimeError(f"Download exceeded {max_bytes} bytes: {url}")
        return data


def verify_sha256(data: bytes, expected_hex: str | None, label: str) -> None:
    if not expected_hex:
        raise RuntimeError(f"Missing expected SHA-256 digest for {label}; refusing unverified download")
    clean = expected_hex.lower().removeprefix("sha256:").strip()
    if len(clean) != 64 or any(c not in "0123456789abcdef" for c in clean):
        raise RuntimeError(f"Invalid SHA-256 digest format for {label}: {expected_hex!r}")
    actual = hashlib.sha256(data).hexdigest().lower()
    if actual != clean:
        raise RuntimeError(f"SHA-256 mismatch for {label}: expected {clean}, got {actual}")
    print(f"Verified SHA-256 for {label}: {actual[:12]}…")


def fetch_mihomo_android(
    abis: list[str],
    core_spec: tuple[str, str, str] | None = None,
) -> None:
    repo, asset_prefix, wanted_tag = core_spec or load_core_spec()
    validate_core_spec(repo, asset_prefix, wanted_tag)
    print(f"Fetching {repo} ({wanted_tag}) Android binaries...")
    endpoint = github_release_endpoint(repo, wanted_tag)
    rel = json.loads(http_get_bytes(endpoint))
    assets = rel.get("assets", [])

    # Load all optional checksum files (checksums.txt, sha256sums*, SHA256SUMS*) from official repo URLs
    checksums: dict[str, str] = {}
    for a in assets:
        if not is_checksums_asset_name(a.get("name")):
            continue
        cs_url = a.get("browser_download_url") or ""
        if not is_official_repo_download_url(cs_url, repo):
            continue
        txt = http_get_bytes(cs_url, max_bytes=2 * 1024 * 1024).decode("utf-8", "ignore")
        checksums.update(parse_checksums_file(txt))

    esc = re.escape(asset_prefix)
    # Require `v<digits>.` for semver tags so `v2-`, `v3-`, `go1xx`, `compressed` never match as version tags
    ver_pat = r"(?:v\d+\.[0-9A-Za-z._+-]+|alpha-[0-9A-Za-z._+-]+|beta-[0-9A-Za-z._+-]+)"
    patterns = {
        "arm64-v8a": re.compile(rf"^{esc}-android-arm64-v8-{ver_pat}\.gz$", re.IGNORECASE),
        "armeabi-v7a": re.compile(rf"^{esc}-android-armv7-{ver_pat}\.gz$", re.IGNORECASE),
        "x86_64": re.compile(
            rf"^{esc}-android-amd64-(?:v1-|compatible-)?{ver_pat}\.gz$",
            re.IGNORECASE,
        ),
    }

    def is_clean_variant(name: str) -> bool:
        nl = name.lower()
        return (
            not _GO_LEGACY_RE.search(nl)
            and "-compressed-" not in nl
            and "-v2-" not in nl
            and "-v3-" not in nl
        )

    for abi in abis:
        pat = patterns.get(abi)
        if not pat:
            continue
        asset = next(
            (a for a in assets if pat.match(a.get("name", "")) and is_clean_variant(a.get("name", ""))),
            None,
        )
        if not asset:
            # Relaxed fallback excluding go1xx, v2/v3 AVX, and UPX -compressed- variants
            prefix = {
                "arm64-v8a": f"{asset_prefix}-android-arm64-",
                "armeabi-v7a": f"{asset_prefix}-android-armv7-",
                "x86_64": f"{asset_prefix}-android-amd64-",
            }[abi].lower()
            asset = next(
                (
                    a
                    for a in assets
                    if a.get("name", "").lower().startswith(prefix)
                    and a.get("name", "").lower().endswith(".gz")
                    and is_clean_variant(a.get("name", ""))
                ),
                None,
            )
        if not asset:
            raise RuntimeError(f"Could not find {repo} Android asset for ABI {abi}")

        name = asset["name"]
        dl_url = asset.get("browser_download_url", "")
        if not is_official_repo_download_url(dl_url, repo):
            raise RuntimeError(f"Refusing untrusted Android core download URL: {dl_url}")
        print(f"Downloading {name} -> jniLibs/{abi}/libmihomo.so")
        raw = http_get_bytes(dl_url)
        expected = asset.get("digest") or checksums.get(name.lower())
        verify_sha256(raw, expected, name)

        dest_file = JNI_LIBS / abi / "libmihomo.so"
        with gzip.GzipFile(fileobj=io.BytesIO(raw)) as gz:
            decompressed = gz.read(MAX_DECOMPRESSED_BYTES + 1)
            if len(decompressed) > MAX_DECOMPRESSED_BYTES:
                raise RuntimeError(f"Decompressed {name} exceeds {MAX_DECOMPRESSED_BYTES} bytes")
            _write_bytes_atomic(dest_file, decompressed, mode=0o755)


def _find_android_ndk() -> Path:
    for env_key in ("ANDROID_NDK_HOME", "ANDROID_NDK_ROOT"):
        raw = os.environ.get(env_key)
        if raw and Path(raw).is_dir():
            return Path(raw)
    sdk_root = os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT")
    if sdk_root:
        ndk_parent = Path(sdk_root) / "ndk"
        if ndk_parent.is_dir():
            candidates = sorted(
                (p for p in ndk_parent.iterdir() if p.is_dir()),
                key=lambda p: [int(x) if x.isdigit() else 0 for x in re.split(r"([0-9]+)", p.name)],
            )
            if candidates:
                return candidates[-1]
    raise RuntimeError(
        "Android NDK not found. Set ANDROID_NDK_HOME / ANDROID_NDK_ROOT or install NDK under ANDROID_HOME/ndk/."
    )


def _resolve_ndk_clang(ndk_dir: Path, abi: str, api_level: int = 24) -> tuple[Path, str]:
    triples = {
        "arm64-v8a": f"aarch64-linux-android{api_level}",
        "armeabi-v7a": f"armv7a-linux-androideabi{api_level}",
        "x86_64": f"x86_64-linux-android{api_level}",
    }
    triple = triples.get(abi)
    if not triple:
        raise RuntimeError(f"Unsupported Android ABI for Mihomo cmfa build: {abi}")
    prebuilt_root = ndk_dir / "toolchains" / "llvm" / "prebuilt"
    if not prebuilt_root.is_dir():
        raise RuntimeError(f"NDK LLVM prebuilt directory not found: {prebuilt_root}")
    host_dirs = [p for p in prebuilt_root.iterdir() if p.is_dir()]
    if not host_dirs:
        raise RuntimeError(f"No host LLVM toolchain found under: {prebuilt_root}")
    if os.name == "nt":
        preferred_hosts = ("windows-x86_64", "windows")
    elif sys.platform == "darwin":
        preferred_hosts = ("darwin-arm64", "darwin-x86_64")
    else:
        preferred_hosts = ("linux-x86_64", "linux-aarch64")
    selected_host = next(
        (d for pref in preferred_hosts for d in host_dirs if d.name.lower() == pref),
        host_dirs[0],
    )
    bin_dir = selected_host / "bin"
    candidates = [bin_dir / f"{triple}-clang.cmd", bin_dir / f"{triple}-clang"] if os.name == "nt" else [bin_dir / f"{triple}-clang"]
    # Also allow clang.exe / clang with explicit --target=<triple> if wrapper isn't present.
    fallback = bin_dir / ("clang.exe" if os.name == "nt" else "clang")
    for cand in candidates:
        if cand.is_file():
            return cand, triple
    if fallback.is_file():
        return fallback, triple
    raise RuntimeError(f"Could not find NDK clang compiler for {abi} in {bin_dir}")


def _resolve_mihomo_tag(repo: str, wanted_tag: str) -> str:
    if not wanted_tag or wanted_tag.lower() == "latest":
        endpoint = github_release_endpoint(repo, "latest")
        rel = json.loads(http_get_bytes(endpoint))
        tag = str(rel.get("tag_name") or "").strip()
        if not tag:
            raise RuntimeError(f"Could not resolve latest release tag for {repo}")
        validate_core_spec(repo, "mihomo", tag)
        return tag
    return wanted_tag


_BUILD_SECRET_ENV_KEYS = (
    "ANDROID_KEYSTORE_BASE64",
    "ANDROID_KEYSTORE_PATH",
    "ANDROID_KEYSTORE_PASSWORD",
    "ANDROID_KEY_ALIAS",
    "ANDROID_KEY_PASSWORD",
    "GITHUB_TOKEN",
    "GH_TOKEN",
)


def _sanitized_build_env() -> dict[str, str]:
    """Return a copy of os.environ without release signing or GitHub token secrets."""
    env = os.environ.copy()
    for key in _BUILD_SECRET_ENV_KEYS:
        env.pop(key, None)
    return env


def build_mihomo_cmfa(
    abis: list[str],
    core_spec: tuple[str, str, str] | None = None,
    go_bin: str = "go",
    api_level: int = 24,
    core_preset: str | None = None,
) -> None:
    """Build official MetaCubeX/mihomo with `-tags with_gvisor,cmfa` for non-root Direct TUN FD."""
    go_exe = shutil.which(go_bin) or (go_bin if Path(go_bin).is_file() else None)
    if not go_exe:
        raise RuntimeError(
            f"Go compiler ({go_bin!r}) not found. Install Go or pass --go-bin <path/to/go>."
        )
    go_path = Path(go_exe).resolve()
    repo, _prefix, wanted_tag = core_spec or load_core_spec()
    validate_core_spec(repo, "mihomo", wanted_tag)
    resolved_tag = _resolve_mihomo_tag(repo, wanted_tag)
    commit_pin = load_core_commit_pin(core_preset)
    ndk_dir = _find_android_ndk()
    build_time = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")

    go_arch_env = {
        "arm64-v8a": {"GOARCH": "arm64", "GOARM64": "v8.0"},
        "armeabi-v7a": {"GOARCH": "arm", "GOARM": "7"},
        "x86_64": {"GOARCH": "amd64", "GOAMD64": "v1"},
    }

    protect_hook = ROOT / "scripts" / "android" / "qzyrium_android_protect.go"
    if not protect_hook.is_file():
        raise RuntimeError(f"Missing Android protect hook source: {protect_hook}")

    # Skip cloning + CGO build when pinned commit + protect hook + outputs match cache stamp.
    native_cache_dir = ANDROID_DIR / ".native-cache"
    stamp_path = native_cache_dir / "mihomo-cmfa.stamp.json"
    expected_stamp = (
        {
            "repo": repo,
            "tag": resolved_tag,
            "commit": commit_pin,
            "protect_sha256": _sha256_file(protect_hook),
            "abis": sorted(abis),
        }
        if commit_pin
        else None
    )
    if expected_stamp is not None and stamp_path.is_file():
        try:
            cached_stamp = json.loads(stamp_path.read_text(encoding="utf-8"))
        except Exception:
            cached_stamp = None
        if cached_stamp == expected_stamp and all(
            (JNI_LIBS / abi / "libmihomo.so").is_file()
            and _file_contains_marker(JNI_LIBS / abi / "libmihomo.so", b"QZYRIUM_PROTECT_SOCK")
            for abi in abis
        ):
            for abi in abis:
                if abi in ("arm64-v8a", "x86_64"):
                    _check_elf64_16k_alignment(JNI_LIBS / abi / "libmihomo.so")
            print(f"Reusing cached verified libmihomo.so ({repo}@{resolved_tag} {commit_pin[:12]})")
            return

    print(f"Building {repo} ({resolved_tag}) with tags 'with_gvisor,cmfa' using {go_path} and NDK {ndk_dir}...")
    clone_url = f"https://github.com/{repo}.git"
    with tempfile.TemporaryDirectory(prefix="qzyrium-mihomo-src-") as tmp_dir:
        src_dir = Path(tmp_dir) / "mihomo"
        clean_env = _sanitized_build_env()
        subprocess.run(
            ["git", "clone", "--depth", "1", "--branch", resolved_tag, clone_url, str(src_dir)],
            env=clean_env,
            check=True,
        )
        if commit_pin:
            head_sha = subprocess.check_output(
                ["git", "rev-parse", "HEAD"], cwd=str(src_dir), env=clean_env, text=True
            ).strip().lower()
            if head_sha != commit_pin:
                raise RuntimeError(
                    f"Core commit pin mismatch for {repo}@{resolved_tag}: expected {commit_pin}, got {head_sha}"
                )
        shutil.copy2(protect_hook, src_dir / "qzyrium_android_protect.go")

        for abi in abis:
            arch_env = go_arch_env.get(abi)
            if not arch_env:
                print(f"Skipping unsupported ABI for Mihomo cmfa build: {abi}")
                continue
            cc, triple = _resolve_ndk_clang(ndk_dir, abi, api_level=api_level)
            dest_dir = JNI_LIBS / abi
            dest_dir.mkdir(parents=True, exist_ok=True)
            dest_file = dest_dir / "libmihomo.so"
            tmp_out = dest_dir / ".libmihomo.so.tmp"

            env = _sanitized_build_env()
            env["PATH"] = f"{go_path.parent}{os.pathsep}{env.get('PATH', '')}"
            env["GOOS"] = "android"
            env["CGO_ENABLED"] = "1"
            env["CC"] = str(cc)
            is_64bit = abi in ("arm64-v8a", "x86_64")
            page_flag = " -Wl,-z,max-page-size=16384" if is_64bit else ""
            if cc.name in ("clang", "clang.exe"):
                env["CGO_CFLAGS"] = f"--target={triple}"
                env["CGO_LDFLAGS"] = f"--target={triple}{page_flag}"
            elif page_flag:
                env["CGO_LDFLAGS"] = page_flag.strip()
            env.update(arch_env)

            # Avoid nested single quotes inside -ldflags so Windows/Linux/macOS behave identically.
            ldflags = (
                f"-X github.com/metacubex/mihomo/constant.Version={resolved_tag} "
                f"-X github.com/metacubex/mihomo/constant.BuildTime={build_time} "
                "-w -s -buildid="
            )
            cmd = [
                str(go_path),
                "build",
                "-tags",
                "with_gvisor,cmfa",
                "-trimpath",
                "-ldflags",
                ldflags,
                "-o",
                str(tmp_out),
                ".",
            ]
            print(f">>> [abi={abi}, GOARCH={arch_env['GOARCH']}] {' '.join(cmd)}")
            try:
                subprocess.run(cmd, cwd=str(src_dir), env=env, check=True)
                tmp_out.chmod(0o755)
                if is_64bit:
                    _check_elf64_16k_alignment(tmp_out)
                if not _file_contains_marker(tmp_out, b"QZYRIUM_PROTECT_SOCK"):
                    raise RuntimeError(
                        f"{dest_file.relative_to(ROOT)} is missing QZYRIUM_PROTECT_SOCK protect hook marker"
                    )
                os.replace(tmp_out, dest_file)
            except Exception:
                tmp_out.unlink(missing_ok=True)
                raise
            print(f"Built {dest_file.relative_to(ROOT)} ({dest_file.stat().st_size} bytes)")
        if expected_stamp is not None:
            _write_bytes_atomic(
                stamp_path,
                json.dumps(expected_stamp, sort_keys=True).encode("utf-8"),
            )


def fetch_hev_socks5_tunnel(abis: list[str], strict: bool = False) -> None:
    repo, wanted_tag, locked_sha256 = load_hev_tunnel_spec()
    native_cache_dir = ANDROID_DIR / ".native-cache"
    stamp_path = native_cache_dir / "hev-tunnel.stamp.json"
    expected_stamp = (
        {
            "repo": repo,
            "tag": wanted_tag,
            "sha256": locked_sha256,
            "abis": sorted(abis),
        }
        if locked_sha256
        else None
    )
    if expected_stamp is not None and stamp_path.is_file():
        try:
            cached_stamp = json.loads(stamp_path.read_text(encoding="utf-8"))
        except Exception:
            cached_stamp = None
        if cached_stamp == expected_stamp and all(
            (JNI_LIBS / abi / "libhev-socks5-tunnel.so").is_file() for abi in abis
        ):
            print(f"Reusing cached verified libhev-socks5-tunnel.so ({repo}@{wanted_tag})")
            return
    print(f"Fetching {repo} ({wanted_tag}) Android native libraries...")
    try:
        endpoint = github_release_endpoint(repo, wanted_tag)
        rel = json.loads(http_get_bytes(endpoint))
        assets = rel.get("assets", [])
        aar = next(
            (
                a
                for a in assets
                if a.get("name", "").endswith(".aar")
                or (
                    a.get("name", "").endswith(".zip")
                    and "android" in a.get("name", "").lower()
                )
            ),
            None,
        )
        if not aar:
            raise RuntimeError(f"No prebuilt Android AAR found in {repo} release")
        aar_url = aar.get("browser_download_url", "")
        if not is_official_repo_download_url(aar_url, repo):
            raise RuntimeError(f"Refusing untrusted hev-socks5-tunnel download URL: {aar_url}")
        raw = http_get_bytes(aar_url)
        expected_sha = locked_sha256 or aar.get("digest")
        verify_sha256(raw, expected_sha, aar["name"])
        extracted_abis: set[str] = set()
        with zipfile.ZipFile(io.BytesIO(raw)) as zf:
            for member in zf.namelist():
                if not member.endswith("libhev-socks5-tunnel.so"):
                    continue
                for abi in abis:
                    if f"/{abi}/" in f"/{member}":
                        with zf.open(member) as mf:
                            lib_bytes = mf.read(MAX_DECOMPRESSED_BYTES + 1)
                            if len(lib_bytes) > MAX_DECOMPRESSED_BYTES:
                                raise RuntimeError(f"Extracted {member} exceeds {MAX_DECOMPRESSED_BYTES} bytes")
                            _write_bytes_atomic(JNI_LIBS / abi / "libhev-socks5-tunnel.so", lib_bytes)
                        print(f"Extracted jniLibs/{abi}/libhev-socks5-tunnel.so")
                        extracted_abis.add(abi)
        missing_abis = [abi for abi in abis if abi not in extracted_abis]
        if missing_abis:
            raise RuntimeError(
                f"Expected libhev-socks5-tunnel.so for ABIs {', '.join(abis)}, missing: {', '.join(missing_abis)}"
            )
        if expected_stamp is not None:
            _write_bytes_atomic(
                stamp_path,
                json.dumps(expected_stamp, sort_keys=True).encode("utf-8"),
            )
    except Exception as exc:
        msg = str(exc).lower()
        is_security_error = any(
            tok in msg for tok in ("sha-256", "sha256", "untrusted", "checksum", "refusing")
        )
        if strict or is_security_error:
            raise
        print(f"Warning: Could not fetch hev-socks5-tunnel automatically ({exc}); continuing without it.")


def fetch_geodata_assets() -> None:
    GEO_ASSETS.mkdir(parents=True, exist_ok=True)
    for item in load_geodata_lock():
        name = item["name"]
        url = item["url"]
        expected = item["sha256"].lower()
        dst = GEO_ASSETS / name
        if dst.is_file():
            actual = _sha256_file(dst)
            if actual == expected:
                print(f"Verified existing geodata {name}: {actual[:12]}…")
                continue
        print(f"Downloading locked geodata {name}...")
        data = http_get_bytes(url)
        verify_sha256(data, expected, name)
        _write_bytes_atomic(dst, data)


def build_rust_jni(abis: list[str], release: bool, profile: str | None = None) -> None:
    cmd = ["cargo", "ndk"]
    for abi in abis:
        cmd.extend(["-t", abi])
    cmd.extend(["-o", str(JNI_LIBS), "build", "--locked", "-p", "qzyrium-mobile"])
    if release:
        # Use mobile-release (panic = "unwind") so JNI catch_unwind guards stay active.
        cmd.extend(["--profile", "mobile-release"])
    elif profile:
        cmd.extend(["--profile", profile])
    print(f">>> {' '.join(cmd)}")
    subprocess.run(cmd, cwd=str(ROOT), env=_sanitized_build_env(), check=True)


def _check_elf64_16k_alignment(so_path: Path) -> None:
    import struct

    data = so_path.read_bytes()
    if len(data) < 64 or data[:4] != b"\x7fELF" or data[4] != 2:
        return
    e_phoff = struct.unpack_from("<Q", data, 32)[0]
    e_phentsize, e_phnum = struct.unpack_from("<HH", data, 54)
    for idx in range(e_phnum):
        off = e_phoff + idx * e_phentsize
        if off + 56 > len(data):
            break
        p_type = struct.unpack_from("<I", data, off)[0]
        if p_type == 1:  # PT_LOAD
            p_align = struct.unpack_from("<Q", data, off + 48)[0]
            if p_align < 0x4000:
                raise RuntimeError(
                    f"{so_path.relative_to(ROOT)} PT_LOAD segment #{idx} has p_align={hex(p_align)} < 0x4000 (Android 15+ 16KB page requirement)"
                )


def _expected_jni_symbols() -> list[str]:
    native_kt = (
        ANDROID_DIR / "app" / "src" / "main" / "java" / "com" / "qzyrium" / "vpn" / "NativeCore.kt"
    ).read_text(encoding="utf-8")
    return [
        f"Java_com_qzyrium_vpn_NativeCore_{m}"
        for m in re.findall(r"\bexternal\s+fun\s+([A-Za-z0-9_]+)\s*\(", native_kt)
    ]


def verify_jni_libs(abis: list[str], require_all: bool, prune_abis: bool = False) -> None:
    if prune_abis and JNI_LIBS.is_dir():
        for child in list(JNI_LIBS.iterdir()):
            if child.is_dir() and child.name not in abis:
                shutil.rmtree(child)
                print(f"Pruned unselected ABI directory: {child.relative_to(ROOT)}")

    expected_syms = _expected_jni_symbols()
    required_libs = (
        ["libqzyrium_mobile.so", "libmihomo.so", "libhev-socks5-tunnel.so"]
        if require_all
        else ["libqzyrium_mobile.so"]
    )
    for abi in abis:
        abi_dir = JNI_LIBS / abi
        for lib_name in required_libs:
            so = abi_dir / lib_name
            if not so.is_file() or so.stat().st_size == 0:
                raise RuntimeError(f"Missing or empty native library: {so.relative_to(ROOT)}")
        if abi in ("arm64-v8a", "x86_64") and abi_dir.is_dir():
            for so in sorted(abi_dir.glob("*.so")):
                if so.is_file() and so.stat().st_size > 0:
                    _check_elf64_16k_alignment(so)
        mobile_so = abi_dir / "libqzyrium_mobile.so"
        if mobile_so.is_file() and expected_syms:
            raw = mobile_so.read_bytes()
            missing = [s for s in expected_syms if (s + "\0").encode("ascii") not in raw]
            if missing:
                raise RuntimeError(
                    f"{mobile_so.relative_to(ROOT)} is missing {len(missing)} JNI symbol(s): {', '.join(missing[:5])}"
                )
    print(f"Verified JNI libraries and {len(expected_syms)} JNI symbols for ABIs: {', '.join(abis)}")


def copy_geo_assets() -> None:
    GEO_ASSETS.mkdir(parents=True, exist_ok=True)
    search_dirs = [
        ROOT / "resources" / "files",
    ]
    for item in load_geodata_lock():
        name = item["name"]
        expected = item["sha256"].lower()
        for src_dir in search_dirs:
            candidate = src_dir / name
            if candidate.is_file() and candidate.stat().st_size > 0:
                actual = hashlib.sha256(candidate.read_bytes()).hexdigest().lower()
                if actual == expected:
                    shutil.copy2(candidate, GEO_ASSETS / name)
                    print(f"Copied verified geo asset: {name}")
                    break
                print(f"Skipping {candidate} (SHA-256 mismatch with resources.lock.json)")


def copy_mihomo_binaries(
    mihomo_dir: Path | None,
    abis: list[str],
    asset_prefix: str = "mihomo",
) -> None:
    if not mihomo_dir or not mihomo_dir.is_dir():
        return
    prefixes = [asset_prefix.lower()]
    if "mihomo" not in prefixes:
        prefixes.append("mihomo")
    mapping = {
        "arm64-v8a": [
            *[f"{p}-android-arm64-v8" for p in prefixes],
            *[f"{p}-android-arm64" for p in prefixes],
            "libmihomo-arm64-v8a.so",
        ],
        "armeabi-v7a": [
            *[f"{p}-android-armv7" for p in prefixes],
            "libmihomo-armeabi-v7a.so",
        ],
        "x86_64": [
            *[f"{p}-android-amd64" for p in prefixes],
            *[f"{p}-android-x86_64" for p in prefixes],
            "libmihomo-x86_64.so",
        ],
    }
    for abi in abis:
        dest_dir = JNI_LIBS / abi
        dest_dir.mkdir(parents=True, exist_ok=True)
        for cand_name in mapping.get(abi, []):
            src = mihomo_dir / cand_name
            if src.is_file():
                dst = dest_dir / "libmihomo.so"
                shutil.copy2(src, dst)
                print(f"Bundled {src.name} -> {dst.relative_to(ROOT)}")
                break


def copy_hev_tunnel_libs(hev_dir: Path | None, abis: list[str]) -> None:
    if not hev_dir or not hev_dir.is_dir():
        return
    for abi in abis:
        candidates = [
            hev_dir / abi / "libhev-socks5-tunnel.so",
            hev_dir / f"libhev-socks5-tunnel-{abi}.so",
        ]
        for src in candidates:
            if src.is_file():
                dest_dir = JNI_LIBS / abi
                dest_dir.mkdir(parents=True, exist_ok=True)
                dst = dest_dir / "libhev-socks5-tunnel.so"
                shutil.copy2(src, dst)
                print(f"Bundled {src} -> {dst.relative_to(ROOT)}")
                break


def read_android_version() -> tuple[str, int]:
    gradle = (ANDROID_DIR / "app" / "build.gradle.kts").read_text(encoding="utf-8")
    ver_match = re.search(r'\bversionName\s*=\s*"([^"]+)"', gradle)
    code_match = re.search(r'\bversionCode\s*=\s*(\d+)', gradle)
    if not ver_match or not code_match:
        raise RuntimeError("Could not read versionName/versionCode from android/app/build.gradle.kts")
    version_name = ver_match.group(1).strip()
    version_code = int(code_match.group(1))
    if version_code < 1:
        raise RuntimeError(f"Invalid Android versionCode: {version_code}")
    mobile_toml = tomllib.loads((ROOT / "crates" / "qzyrium-mobile" / "Cargo.toml").read_text(encoding="utf-8"))
    mobile_ver = str(mobile_toml["package"]["version"]).strip()
    if mobile_ver != version_name:
        raise RuntimeError(
            f"Version drift: crates/qzyrium-mobile/Cargo.toml has {mobile_ver!r}, "
            f"but android/app/build.gradle.kts has versionName {version_name!r}"
        )
    return version_name, version_code


def run_gradle(release: bool, lint: bool = False, run_tests: bool = False, abis: list[str] | None = None) -> None:
    wrapper = ANDROID_DIR / ("gradlew.bat" if os.name == "nt" else "gradlew")
    gradle_bin = str(wrapper) if wrapper.exists() else ("gradle.bat" if os.name == "nt" else "gradle")
    tasks = []
    if run_tests:
        tasks.append(":app:testDebugUnitTest")
    if lint:
        tasks.append(":app:lintDebug")
    tasks.append(":app:assembleRelease" if release else ":app:assembleDebug")
    extra_args = [f"-PtargetAbis={','.join(abis)}"] if abis else []
    run([gradle_bin, *extra_args, *tasks], cwd=ANDROID_DIR)


def main() -> int:
    parser = argparse.ArgumentParser(description="Build Qzyrium Clash Android & Android TV APK")
    parser.add_argument(
        "--check-tag",
        default=None,
        help="Verify Android release tag (expected android-v<versionName>) against build.gradle.kts and print versionName",
    )
    parser.add_argument("--release", action="store_true", help="Build release APK & Rust libs")
    parser.add_argument(
        "--profile",
        default=None,
        help="Optional Cargo profile for non-release builds (e.g. ci)",
    )
    parser.add_argument("--test", action="store_true", help="Run Android JVM unit tests (:app:testDebugUnitTest)")
    parser.add_argument("--lint", action="store_true", help="Run Android Lint (:app:lintDebug) during Gradle build")
    parser.add_argument(
        "--fetch-deps",
        action="store_true",
        help="Automatically download official Android Mihomo, hev-socks5-tunnel & geodata",
    )
    parser.add_argument(
        "--build-mihomo-cmfa",
        action="store_true",
        help="Build libmihomo.so from official MetaCubeX/mihomo tag with -tags with_gvisor,cmfa (enables non-root Direct TUN FD)",
    )
    parser.add_argument(
        "--go-bin",
        default="go",
        help="Path to Go executable used by --build-mihomo-cmfa (default: go)",
    )
    parser.add_argument("--skip-rust", action="store_true", help="Skip cargo-ndk build")
    parser.add_argument("--skip-gradle", action="store_true", help="Skip Gradle APK build")
    parser.add_argument("--abis", nargs="+", default=DEFAULT_ABIS, help="Target Android ABIs")
    parser.add_argument(
        "--prune-abis",
        action="store_true",
        help="Delete jniLibs/<abi> directories not included in --abis",
    )
    parser.add_argument(
        "--mihomo-dir",
        type=Path,
        default=None,
        help="Optional directory with prebuilt mihomo-android-* binaries to bundle as libmihomo.so",
    )
    parser.add_argument(
        "--core-preset",
        default=os.environ.get("CORE_PRESET"),
        help="Core preset from scripts/resources.lock.json (e.g. mihomo, prizrak)",
    )
    parser.add_argument(
        "--core-repo",
        default=os.environ.get("CORE_REPO"),
        help="Override GitHub repository for Android core download (owner/repo)",
    )
    parser.add_argument(
        "--core-prefix",
        default=os.environ.get("CORE_PREFIX"),
        help="Override release asset prefix (e.g. mihomo, prizrak-core)",
    )
    parser.add_argument(
        "--core-tag",
        default=os.environ.get("CORE_TAG"),
        help="Override release tag (default: latest)",
    )
    parser.add_argument(
        "--hev-dir",
        type=Path,
        default=None,
        help="Optional directory with prebuilt libhev-socks5-tunnel.so per ABI for non-root TUN",
    )
    args = parser.parse_args()

    if args.check_tag is not None:
        version_name, _version_code = read_android_version()
        expected = f"android-v{version_name}"
        if args.check_tag != expected:
            parser.error(f"Expected Android release tag {expected}, got {args.check_tag!r}")
        print(version_name)
        return 0

    if not args.skip_rust:
        build_rust_jni(args.abis, args.release, profile=args.profile)
    copy_geo_assets()
    core_spec = load_core_spec(args.core_preset, args.core_repo, args.core_prefix, args.core_tag)
    if args.build_mihomo_cmfa:
        build_mihomo_cmfa(args.abis, core_spec, go_bin=args.go_bin, core_preset=args.core_preset)
    if args.fetch_deps:
        if not args.build_mihomo_cmfa:
            fetch_mihomo_android(args.abis, core_spec)
        fetch_hev_socks5_tunnel(args.abis, strict=args.release)
        fetch_geodata_assets()
    copy_mihomo_binaries(args.mihomo_dir, args.abis, asset_prefix=core_spec[1])
    copy_hev_tunnel_libs(args.hev_dir, args.abis)
    verify_jni_libs(args.abis, require_all=args.release, prune_abis=args.prune_abis)
    if not args.skip_gradle:
        run_gradle(args.release, lint=args.lint, run_tests=args.test, abis=args.abis)
    print("Android build pipeline finished successfully.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
