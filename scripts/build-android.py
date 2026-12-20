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
import tomllib
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ANDROID_DIR = ROOT / "android"
JNI_LIBS = ANDROID_DIR / "app" / "src" / "main" / "jniLibs"
GEO_ASSETS = ANDROID_DIR / "app" / "src" / "main" / "assets" / "geo"
DEFAULT_ABIS = ["arm64-v8a", "armeabi-v7a", "x86_64"]
USER_AGENT = "QzyriumClash-AndroidBuilder/1.0"
RESOURCES_LOCK_PATH = ROOT / "scripts" / "resources.lock.json"
MAX_DECOMPRESSED_BYTES = 200 * 1024 * 1024
_REPO_PART_RE = re.compile(r"^[A-Za-z0-9_-](?:[A-Za-z0-9._-]{0,98}[A-Za-z0-9_-])?$")
_PREFIX_RE = re.compile(r"^[A-Za-z0-9_-](?:[A-Za-z0-9._-]{0,62}[A-Za-z0-9_-])?$")
_TAG_RE = re.compile(r"^[A-Za-z0-9_+-](?:[A-Za-z0-9._+-]{0,94}[A-Za-z0-9_+-])?$")


class _HttpsOnlyRedirectHandler(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        resolved = urllib.parse.urljoin(req.full_url, newurl)
        if urllib.parse.urlparse(resolved).scheme != "https":
            raise RuntimeError(f"Refusing non-HTTPS redirect target: {resolved}")
        return super().redirect_request(req, fp, code, msg, headers, resolved)


_HTTPS_OPENER = urllib.request.build_opener(_HttpsOnlyRedirectHandler)


def load_geodata_lock() -> list[dict[str, str]]:
    lock = json.loads(RESOURCES_LOCK_PATH.read_text(encoding="utf-8"))
    return lock["geodata"]["files"]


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


def _validate_core_spec(repo: str, prefix: str, tag: str) -> None:
    parts = repo.split("/")
    if len(parts) != 2 or not all(_REPO_PART_RE.match(p) and ".." not in p for p in parts):
        raise RuntimeError(f"Invalid GitHub repository {repo!r} (expected 'owner/repo')")
    if not _PREFIX_RE.match(prefix) or ".." in prefix:
        raise RuntimeError(f"Invalid core asset prefix {prefix!r}")
    if tag and tag.lower() != "latest" and (not _TAG_RE.match(tag) or ".." in tag):
        raise RuntimeError(f"Invalid core release tag {tag!r}")


def _is_official_repo_download_url(url: str, repo: str) -> bool:
    parsed = urllib.parse.urlparse(url)
    return (
        parsed.scheme == "https"
        and (parsed.hostname or "").lower() == "github.com"
        and parsed.path.lower().startswith(f"/{repo.lower()}/releases/download/")
    )


def load_core_spec(
    preset: str | None = None,
    repo: str | None = None,
    prefix: str | None = None,
    tag: str | None = None,
) -> tuple[str, str, str]:
    lock = json.loads(RESOURCES_LOCK_PATH.read_text(encoding="utf-8"))
    cfg = dict(lock.get("core") or {})
    presets = cfg.get("presets") or {}
    if preset:
        if preset not in presets:
            raise RuntimeError(f"Unknown core preset {preset!r} (available: {', '.join(sorted(presets))})")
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
    _validate_core_spec(resolved_repo, resolved_prefix, resolved_tag)
    return resolved_repo, resolved_prefix, resolved_tag


def fetch_mihomo_android(
    abis: list[str],
    core_spec: tuple[str, str, str] | None = None,
) -> None:
    repo, asset_prefix, wanted_tag = core_spec or load_core_spec()
    _validate_core_spec(repo, asset_prefix, wanted_tag)
    print(f"Fetching {repo} ({wanted_tag}) Android binaries...")
    encoded_tag = urllib.parse.quote(wanted_tag, safe="")
    endpoint = (
        f"https://api.github.com/repos/{repo}/releases/latest"
        if not wanted_tag or wanted_tag.lower() == "latest"
        else f"https://api.github.com/repos/{repo}/releases/tags/{encoded_tag}"
    )
    rel = json.loads(http_get_bytes(endpoint))
    assets = rel.get("assets", [])

    # Load all optional checksum files (checksums.txt, sha256sums*, SHA256SUMS*) from official repo URLs
    checksums: dict[str, str] = {}
    for a in assets:
        aname = (a.get("name") or "").lower()
        if aname != "checksums.txt" and not aname.startswith("sha256sums"):
            continue
        cs_url = a.get("browser_download_url") or ""
        if not _is_official_repo_download_url(cs_url, repo):
            continue
        txt = http_get_bytes(cs_url, max_bytes=2 * 1024 * 1024).decode("utf-8", "ignore")
        for line in txt.splitlines():
            parts = line.strip().split()
            if len(parts) >= 2 and len(parts[0]) == 64:
                fname = parts[-1].lstrip("*").removeprefix("./")
                checksums[fname.lower()] = parts[0].lower()

    esc = re.escape(asset_prefix)
    # Require `v<digits>.` for semver tags so `v2-`, `v3-`, `go1xx`, `compressed` never match as version tags
    ver_pat = r"(?:v\d+\.[0-9A-Za-z._+-]+|alpha-[0-9A-Za-z._+-]+|beta-[0-9A-Za-z._+-]+)"
    go_legacy_re = re.compile(r"-go1\d", re.IGNORECASE)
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
            not go_legacy_re.search(nl)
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
        if not _is_official_repo_download_url(dl_url, repo):
            raise RuntimeError(f"Refusing untrusted Android core download URL: {dl_url}")
        print(f"Downloading {name} -> jniLibs/{abi}/libmihomo.so")
        raw = http_get_bytes(dl_url)
        expected = asset.get("digest") or checksums.get(name.lower())
        verify_sha256(raw, expected, name)

        dest_dir = JNI_LIBS / abi
        dest_dir.mkdir(parents=True, exist_ok=True)
        dest_file = dest_dir / "libmihomo.so"
        with gzip.GzipFile(fileobj=io.BytesIO(raw)) as gz:
            decompressed = gz.read(MAX_DECOMPRESSED_BYTES + 1)
            if len(decompressed) > MAX_DECOMPRESSED_BYTES:
                raise RuntimeError(f"Decompressed {name} exceeds {MAX_DECOMPRESSED_BYTES} bytes")
            dest_file.write_bytes(decompressed)
        dest_file.chmod(0o755)


def fetch_hev_socks5_tunnel(abis: list[str], strict: bool = False) -> None:
    print("Fetching latest heiher/hev-socks5-tunnel Android native libraries...")
    try:
        rel = json.loads(
            http_get_bytes("https://api.github.com/repos/heiher/hev-socks5-tunnel/releases/latest")
        )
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
            raise RuntimeError("No prebuilt Android AAR found in heiher/hev-socks5-tunnel release")
        aar_url = aar.get("browser_download_url", "")
        if not _is_official_repo_download_url(aar_url, "heiher/hev-socks5-tunnel"):
            raise RuntimeError(f"Refusing untrusted hev-socks5-tunnel download URL: {aar_url}")
        raw = http_get_bytes(aar_url)
        verify_sha256(raw, aar.get("digest"), aar["name"])
        extracted_abis: set[str] = set()
        with zipfile.ZipFile(io.BytesIO(raw)) as zf:
            for member in zf.namelist():
                if not member.endswith("libhev-socks5-tunnel.so"):
                    continue
                for abi in abis:
                    if f"/{abi}/" in f"/{member}":
                        dest_dir = JNI_LIBS / abi
                        dest_dir.mkdir(parents=True, exist_ok=True)
                        with zf.open(member) as mf:
                            lib_bytes = mf.read(MAX_DECOMPRESSED_BYTES + 1)
                            if len(lib_bytes) > MAX_DECOMPRESSED_BYTES:
                                raise RuntimeError(f"Extracted {member} exceeds {MAX_DECOMPRESSED_BYTES} bytes")
                            (dest_dir / "libhev-socks5-tunnel.so").write_bytes(lib_bytes)
                        print(f"Extracted jniLibs/{abi}/libhev-socks5-tunnel.so")
                        extracted_abis.add(abi)
        missing_abis = [abi for abi in abis if abi not in extracted_abis]
        if missing_abis:
            raise RuntimeError(
                f"Expected libhev-socks5-tunnel.so for ABIs {', '.join(abis)}, missing: {', '.join(missing_abis)}"
            )
    except Exception as exc:
        if strict:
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
            actual = hashlib.sha256(dst.read_bytes()).hexdigest().lower()
            if actual == expected:
                print(f"Verified existing geodata {name}: {actual[:12]}…")
                continue
        print(f"Downloading locked geodata {name}...")
        data = http_get_bytes(url)
        verify_sha256(data, expected, name)
        dst.write_bytes(data)


def build_rust_jni(abis: list[str], release: bool) -> None:
    cmd = ["cargo", "ndk"]
    for abi in abis:
        cmd.extend(["-t", abi])
    cmd.extend(["-o", str(JNI_LIBS), "build", "--locked", "-p", "qzyrium-mobile"])
    if release:
        # Use mobile-release (panic = "unwind") so JNI catch_unwind guards stay active.
        cmd.extend(["--profile", "mobile-release"])
    run(cmd, cwd=ROOT)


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


def verify_jni_libs(abis: list[str], require_all: bool) -> None:
    if JNI_LIBS.is_dir():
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
            if abi in ("arm64-v8a", "x86_64"):
                _check_elf64_16k_alignment(so)
        mobile_so = abi_dir / "libqzyrium_mobile.so"
        if mobile_so.is_file() and expected_syms:
            raw = mobile_so.read_bytes()
            missing = [s for s in expected_syms if s.encode("ascii") not in raw]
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
    parser.add_argument("--test", action="store_true", help="Run Android JVM unit tests (:app:testDebugUnitTest)")
    parser.add_argument("--lint", action="store_true", help="Run Android Lint (:app:lintDebug) during Gradle build")
    parser.add_argument(
        "--fetch-deps",
        action="store_true",
        help="Automatically download official Android Mihomo, hev-socks5-tunnel & geodata",
    )
    parser.add_argument("--skip-rust", action="store_true", help="Skip cargo-ndk build")
    parser.add_argument("--skip-gradle", action="store_true", help="Skip Gradle APK build")
    parser.add_argument("--abis", nargs="+", default=DEFAULT_ABIS, help="Target Android ABIs")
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
        build_rust_jni(args.abis, args.release)
    copy_geo_assets()
    core_spec = load_core_spec(args.core_preset, args.core_repo, args.core_prefix, args.core_tag)
    if args.fetch_deps:
        fetch_mihomo_android(args.abis, core_spec)
        fetch_hev_socks5_tunnel(args.abis, strict=args.release)
        fetch_geodata_assets()
    copy_mihomo_binaries(args.mihomo_dir, args.abis, asset_prefix=core_spec[1])
    copy_hev_tunnel_libs(args.hev_dir, args.abis)
    verify_jni_libs(args.abis, require_all=args.release)
    if not args.skip_gradle:
        run_gradle(args.release, lint=args.lint, run_tests=args.test, abis=args.abis)
    print("Android build pipeline finished successfully.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
