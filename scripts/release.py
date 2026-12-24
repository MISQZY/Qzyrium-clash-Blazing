"""Build and smoke-test Blazing packages with Python 3.11+ and the native toolchain."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import gzip
import hashlib
import html
import io
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile
import tarfile
import tomllib
import zipfile

_SCRIPTS_DIR = str(Path(__file__).resolve().parent)
if _SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, _SCRIPTS_DIR)

from _common import (
    MAX_DECOMPRESSED_BYTES,
    _GO_LEGACY_RE,
    github_release_endpoint,
    is_checksums_asset_name,
    is_official_repo_download_url,
    load_core_spec,
    load_geodata_lock,
    load_resources_lock,
    parse_checksums_file,
    validate_core_spec,
)

ROOT = Path(__file__).resolve().parents[1]
OS = platform.system().lower()
MACHINE = platform.machine().lower()
ARCH_TAG = "arm64" if MACHINE in ("arm64", "aarch64") else "x64"
CORE_ARCH = "arm64" if ARCH_TAG == "arm64" else "amd64"
EXT = ".exe" if OS == "windows" else ""
LOCK = load_resources_lock()
VERSION = tomllib.loads((ROOT / "crates/qzyrium-desktop/Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
DESKTOP_VERSION_CRATES = (
    "crates/qzyrium-core/Cargo.toml",
    "crates/qzyrium-service/Cargo.toml",
    "crates/qzyrium-gpui/Cargo.toml",
    "crates/qzyrium-desktop/Cargo.toml",
    "crates/qzyrium-mobile/Cargo.toml",
)


def verify_desktop_crate_versions():
    versions = {
        rel: tomllib.loads((ROOT / rel).read_text(encoding="utf-8"))["package"]["version"]
        for rel in DESKTOP_VERSION_CRATES
    }
    if len(set(versions.values())) != 1:
        details = ", ".join(f"{rel}={ver}" for rel, ver in versions.items())
        raise ValueError(f"Desktop crate version drift detected: {details}")
NAME = f"Qzyrium-clash-Blazing_{VERSION}_{ARCH_TAG}"
CARGO_BIN = "qzyrium-vpn" + EXT
APP = "Qzyrium - Clash (Blaze).exe" if OS == "windows" else "qzyrium-vpn"
CORE = "mihomo" + EXT


def run(*args, **kwargs):
    subprocess.run(args, check=True, **kwargs)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def fetch(url, expected):
    with tempfile.TemporaryDirectory() as work:
        path = Path(work) / "download"
        run("curl.exe" if OS == "windows" else "curl", "-fsSL", "--retry", "3",
            "--max-time", "180", "--max-filesize", "209715200",
            "--proto", "=https", "--proto-redir", "=https", "-o", path, url)
        if digest(path) != expected:
            raise ValueError(f"SHA-256 mismatch: {url}")
        return path.read_bytes()


MAX_DECOMPRESSED_CORE_BYTES = MAX_DECOMPRESSED_BYTES


def resolve_core_spec(preset=None, repo=None, prefix=None, tag=None):
    return load_core_spec(preset, repo, prefix, tag, lock=LOCK)


def _pick_desktop_asset(assets, asset_prefix, os_name=OS, arch_name=CORE_ARCH):
    pref = asset_prefix.lower()
    ext = ".zip" if os_name == "windows" else ".gz"
    base = f"{pref}-{os_name}-{arch_name}-"
    candidates = [
        a for a in assets
        if a.get("name", "").lower().startswith(base) and a.get("name", "").lower().endswith(ext)
    ]
    def first_matching(pred):
        return next((a for a in candidates if pred(a["name"].lower())), None)
    return (
        first_matching(lambda n: n.startswith(f"{base}v1-") and not _GO_LEGACY_RE.search(n) and "-compressed-" not in n)
        or first_matching(lambda n: n.startswith(f"{base}compatible-") and not _GO_LEGACY_RE.search(n) and "-compressed-" not in n)
        or first_matching(lambda n: "-v2-" not in n and "-v3-" not in n and not _GO_LEGACY_RE.search(n) and "-compressed-" not in n)
        or first_matching(lambda n: "-v2-" not in n and "-v3-" not in n and not _GO_LEGACY_RE.search(n))
        or first_matching(lambda _: True)
    )


def _fetch_checksum_fallback(assets, repo, asset_name):
    curl = "curl.exe" if OS == "windows" else "curl"
    wanted = asset_name.lower()
    for a in assets:
        if not is_checksums_asset_name(a.get("name")):
            continue
        url = a.get("browser_download_url") or ""
        if not is_official_repo_download_url(url, repo):
            continue
        try:
            raw = subprocess.check_output(
                [curl, "-fsSL", "--proto", "=https", "--proto-redir", "=https",
                 "--max-time", "30", "--max-filesize", str(2 * 1024 * 1024), url]
            )
        except Exception:
            continue
        checksums = parse_checksums_file(raw.decode("utf-8", "ignore"))
        if wanted in checksums:
            return checksums[wanted]
    return None


def latest_core(core_spec=None):
    repo, asset_prefix, wanted_tag = core_spec or resolve_core_spec()
    validate_core_spec(repo, asset_prefix, wanted_tag)
    cmd = [
        "curl.exe" if OS == "windows" else "curl", "-fsSL", "--proto", "=https",
        "--proto-redir", "=https",
        "--retry", "3", "--max-time", "60",
        "-H", "User-Agent: Qzyrium-Release/1.0",
        "-H", "Accept: application/vnd.github+json",
    ]
    token = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN")
    stdin_cfg = None
    if token:
        if any(ch in token for ch in ("\r", "\n", '"', "\\")):
            raise ValueError("GITHUB_TOKEN contains invalid control or quote characters")
        # Pass Authorization header via stdin config so token never appears in process argv
        cmd.extend(["-K", "-"])
        stdin_cfg = f'header = "Authorization: Bearer {token}"\n'.encode("utf-8")
    endpoint = github_release_endpoint(repo, wanted_tag)
    cmd.append(endpoint)
    release = json.loads(subprocess.check_output(cmd, input=stdin_cfg))
    assets = release.get("assets") or []
    asset = _pick_desktop_asset(assets, asset_prefix)
    if not asset:
        raise ValueError(f"No matching {asset_prefix}-{OS}-{CORE_ARCH} asset available in {repo}. Supply --mihomo PATH.")
    expected_sha = None
    if (asset.get("digest") or "").startswith("sha256:"):
        expected_sha = asset["digest"][7:].lower()
    else:
        expected_sha = _fetch_checksum_fallback(assets, repo, asset["name"])
    if not expected_sha or len(expected_sha) != 64:
        raise ValueError(f"No verified SHA-256 checksum for {asset['name']} in {repo}. Supply --mihomo PATH.")
    dl_url = asset.get("browser_download_url") or ""
    if not is_official_repo_download_url(dl_url, repo):
        raise ValueError(f"Refusing untrusted core download URL: {dl_url}")
    archive = fetch(dl_url, expected_sha)
    if OS == "windows":
        with zipfile.ZipFile(io.BytesIO(archive)) as z:
            exes = [file for file in z.namelist() if file.lower().endswith(".exe")]
            if len(exes) != 1:
                raise ValueError(f"Expected exactly 1 .exe in {asset['name']}, found {len(exes)}")
            with z.open(exes[0]) as member:
                data = member.read(MAX_DECOMPRESSED_CORE_BYTES + 1)
                if len(data) > MAX_DECOMPRESSED_CORE_BYTES:
                    raise ValueError(f"Extracted core binary exceeds {MAX_DECOMPRESSED_CORE_BYTES} bytes")
                return data
    with gzip.GzipFile(fileobj=io.BytesIO(archive)) as gz:
        data = gz.read(MAX_DECOMPRESSED_CORE_BYTES + 1)
        if len(data) > MAX_DECOMPRESSED_CORE_BYTES:
            raise ValueError(f"Decompressed core binary exceeds {MAX_DECOMPRESSED_CORE_BYTES} bytes")
        return data


def prepare_core(dest, source, core_spec=None, explicit_core_spec=False):
    target = dest / "sidecar" / CORE
    target.parent.mkdir(parents=True, exist_ok=True)
    repo, prefix, tag = core_spec or load_core_spec(lock=LOCK)
    stamp_path = target.parent / ".core.stamp.json"
    expected_stamp = (
        {"repo": repo, "prefix": prefix, "tag": tag}
        if tag.lower() != "latest"
        else None
    )
    stamp_matches = False
    if expected_stamp is not None and target.exists() and stamp_path.is_file():
        try:
            stamp_matches = json.loads(stamp_path.read_text(encoding="utf-8")) == expected_stamp
        except Exception:
            stamp_matches = False
    local = source or (None if explicit_core_spec else ROOT / "resources/sidecar" / CORE)
    need_fetch = (
        (not target.exists())
        or (explicit_core_spec and source is None)
        or (source is None and expected_stamp is not None and not stamp_matches)
    )
    if need_fetch:
        use_local = (
            local is not None
            and (
                source is not None
                or (
                    local.is_file()
                    and (
                        expected_stamp is None
                        or (
                            (local.parent / ".core.stamp.json").is_file()
                            and json.loads((local.parent / ".core.stamp.json").read_text(encoding="utf-8"))
                            == expected_stamp
                        )
                    )
                )
            )
        )
        data = local.read_bytes() if use_local else latest_core(core_spec)
        # Write to a temp file and atomically replace so an existing sidecar survives failures.
        fd, tmp_name = tempfile.mkstemp(prefix=f".{target.name}.", suffix=".tmp", dir=str(target.parent))
        tmp_path = Path(tmp_name)
        try:
            with os.fdopen(fd, "wb") as stream:
                stream.write(data)
            tmp_path.chmod(0o755)
            tmp_path.replace(target)
        except Exception:
            tmp_path.unlink(missing_ok=True)
            raise
        if expected_stamp is not None and source is None and dest.resolve() == (ROOT / "resources").resolve():
            stamp_path.write_text(json.dumps(expected_stamp, sort_keys=True), encoding="utf-8")
    if source and digest(target) != digest(source):
        raise ValueError(f"Existing {target} differs from {source}. Use a separate --dest.")
    target.chmod(0o755)
    version = subprocess.check_output([target.resolve(), "-v"], timeout=30, text=True).strip()
    if not version or not any(tok in version.lower() for tok in ("mihomo", "prizrak", "clash", "meta")):
        raise ValueError(f"Invalid Mihomo-compatible executable: {target}")
    print("Core:", version.splitlines()[0], "SHA-256:", digest(target))


def prepare(dest, source=None, core_spec=None, explicit_core_spec=False):
    prepare_core(dest, source, core_spec, explicit_core_spec=explicit_core_spec)
    entries = [(Path("files") / g["name"], g) for g in load_geodata_lock(lock=LOCK)]
    for rel, item in entries:
        target = dest / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        expected = item["sha256"]
        if not target.exists():
            local = ROOT / "resources" / rel
            if local.is_file() and digest(local) == expected:
                shutil.copy2(local, target)
            else:
                data = fetch(item["url"], expected)
                with target.open("xb") as stream:
                    stream.write(data)
        elif digest(target) != expected:
            raise ValueError(f"Unexpected existing {target}. Move it aside before preparing CI resources.")
        print("Verified", rel)


def bundle(dest, source, core_spec=None, explicit_core_spec=False):
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version=1", "--no-deps"], cwd=ROOT))
    binary = Path(meta["target_directory"]) / "release" / CARGO_BIN
    dest.mkdir(parents=True, exist_ok=True)
    shutil.copy2(binary, dest / APP)
    if OS == "windows":
        svc_bin = Path(meta["target_directory"]) / "release" / "qzyrium-service.exe"
        if not svc_bin.is_file():
            raise FileNotFoundError(
                f"Missing {svc_bin}. Build with `cargo build --locked --release -p qzyrium-service --bin qzyrium-service`."
            )
        shutil.copy2(svc_bin, dest / "qzyrium-service.exe")
    prepare(dest / "resources", source, core_spec=core_spec, explicit_core_spec=explicit_core_spec)
    notices = dest / "licenses"
    shutil.copytree(ROOT / "resources/licenses", notices)
    shutil.copyfile(ROOT / "LICENSE", notices / "GPL-3.0")
    for name in ("NOTICE.txt", "LICENSE-GRAPHICS"):
        shutil.copyfile(ROOT / "crates/qzyrium-gpui/assets/flags" / name, notices / ("Twemoji-" + name))
    run(dest / APP, "--check-bundle", cwd=dest, timeout=30)
    binary = dest / "resources/sidecar" / CORE
    with tempfile.TemporaryDirectory() as work:
        config = Path(work) / "check.yaml"
        config.write_text("proxies: []\nrules:\n  - MATCH,DIRECT\n", encoding="utf-8")
        run(binary, "-t", "-d", work, "-f", config, cwd=work, timeout=30)


def windows(work, out, source, core_spec=None, explicit_core_spec=False):
    payload = work / "payload"
    bundle(payload, source, core_spec=core_spec, explicit_core_spec=explicit_core_spec)
    nsis = os.environ.get("MAKENSIS") or shutil.which("makensis") or r"C:\Program Files (x86)\NSIS\makensis.exe"
    def build(kind):
        target = out / (NAME + ("_setup" if kind == "setup" else "") + ".exe")
        file_version = VERSION.split("-")[0].split("+")[0] + ".0"
        run(nsis, "/V2", f"/DVERSION={VERSION}", f"/DFILEVERSION={file_version}", f"/DPAYLOAD={payload}",
            f"/DOUTPUT={target}", f"/D{kind.upper()}", ROOT / "scripts/windows.nsi")
        # This switch extracts the actual packaged payload into a temporary directory.
        run(target, "/CHECKBUNDLE", timeout=120)
        print("Verified", target.name, flush=True)

    with ThreadPoolExecutor(max_workers=2) as pool:
        list(pool.map(build, ("portable", "setup")))


def linux(work, out, source, core_spec=None, explicit_core_spec=False):
    root = work / "root"
    payload = root / "opt/qzyrium-blazing"
    bundle(payload, source, core_spec=core_spec, explicit_core_spec=explicit_core_spec)
    slug = "qzyrium-blazing"
    desktop = root / f"usr/share/applications/{slug}.desktop"
    desktop.parent.mkdir(parents=True)
    desktop.write_text(
        "[Desktop Entry]\nType=Application\nName=Qzyrium - Clash (Blaze)\n"
        f"Exec={slug} %u\nIcon={slug}\nCategories=Network;\nTerminal=false\n"
        "MimeType=x-scheme-handler/clash;x-scheme-handler/clash-meta;"
        "x-scheme-handler/clashmeta;x-scheme-handler/qzyrium;x-scheme-handler/mihomo;\n",
        encoding="utf-8",
    )
    icon = root / f"usr/share/pixmaps/{slug}.png"
    icon.parent.mkdir()
    shutil.copyfile(ROOT / "resources/icon.png", icon)
    launcher = root / "usr/bin" / slug
    launcher.parent.mkdir()
    launcher.symlink_to("../../opt/qzyrium-blazing/qzyrium-vpn")
    with tarfile.open(out / (NAME + ".tar.gz"), "w:gz") as archive:
        archive.add(payload, arcname=slug)

    deb = work / "deb"
    shutil.copytree(root, deb, symlinks=True)
    (deb / "DEBIAN").mkdir()
    maintainer = os.environ.get("DEB_MAINTAINER", "MISQZY <MISQZY@users.noreply.github.com>").strip()
    if not maintainer or any(ch in maintainer for ch in ("\r", "\n")) or any(ord(ch) < 32 for ch in maintainer):
        raise ValueError("DEB_MAINTAINER contains invalid control characters")
    (deb / "DEBIAN/control").write_text(
        f"Package: {slug}\nVersion: {VERSION.replace('-', '~')}\nArchitecture: amd64\n"
        f"Maintainer: {maintainer}\nDescription: Qzyrium VPN desktop client\n"
        "Depends: libgtk-3-0, libxkbcommon-x11-0, libvulkan1, libwayland-client0, libxcb1\n",
        encoding="utf-8",
    )
    run("dpkg-deb", "--root-owner-group", "--build", deb, out / (NAME + ".deb"))
    root_str = str(root)
    if any(ch in root_str for ch in ("%", '"', "\r", "\n", "$", "`")):
        raise ValueError(f"Staging root path contains unsafe characters for RPM spec: {root_str!r}")
    spec = work / "blazing.spec"
    spec.write_text(f"""Name: {slug}
Version: {VERSION.replace('-', '~')}
Release: 1
Summary: Qzyrium VPN desktop client
License: GPL-3.0-only
%global debug_package %{{nil}}
%global __os_install_post %{{nil}}
%description
Qzyrium - Clash (Blaze)
%install
mkdir -p "%{{buildroot}}"
cp -a "{root_str}/." "%{{buildroot}}/"
%files
/opt/qzyrium-blazing
/usr/bin/{slug}
/usr/share/applications/{slug}.desktop
/usr/share/pixmaps/{slug}.png
""", encoding="utf-8")
    run("rpmbuild", "-bb", "--define", f"_topdir {work}/rpm", spec)
    rpm, = (work / "rpm/RPMS").glob("*/*.rpm")
    shutil.copyfile(rpm, out / (NAME + ".rpm"))

    # A type 2 AppImage is a runtime followed by the AppDir squashfs.
    shutil.copyfile(icon, root / icon.name)
    shutil.copyfile(desktop, root / desktop.name)
    (root / "AppRun").symlink_to("opt/qzyrium-blazing/qzyrium-vpn")
    appimage_runtime = LOCK["appimage_runtime"]
    runtime = fetch(appimage_runtime["url"], appimage_runtime["sha256"])
    image = out / (NAME + ".AppImage")
    run("mksquashfs", root, image, "-noappend", "-all-root", "-offset", str(len(runtime)))
    with image.open("r+b") as stream:
        stream.write(runtime)
    image.chmod(0o755)
    run(image, "--appimage-extract-and-run", "--check-bundle", cwd=work, timeout=120)
    run("dpkg-deb", "--info", out / (NAME + ".deb"))
    run("rpm", "-qpl", out / (NAME + ".rpm"))


def render_macos_info_plist(version):
    safe_version = html.escape(version, quote=True)
    schemes = ("clash", "clash-meta", "clashmeta", "qzyrium", "mihomo")
    scheme_xml = "\n".join(f"        <string>{s}</string>" for s in schemes)
    return f"""<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>Qzyrium - Clash (Blaze)</string>
  <key>CFBundleDisplayName</key>
  <string>Qzyrium - Clash (Blaze)</string>
  <key>CFBundleIdentifier</key>
  <string>com.misqzy.qzyrium.clash.blaze</string>
  <key>CFBundleVersion</key>
  <string>{safe_version}</string>
  <key>CFBundleShortVersionString</key>
  <string>{safe_version}</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleExecutable</key>
  <string>qzyrium-vpn</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key>
      <string>Qzyrium Subscription URL</string>
      <key>CFBundleURLSchemes</key>
      <array>
{scheme_xml}
      </array>
    </dict>
  </array>
</dict>
</plist>
"""


def build_macos_icns(work, src_png, dst_icns):
    iconset = work / "AppIcon.iconset"
    iconset.mkdir(parents=True, exist_ok=True)
    sizes = (
        (16, "icon_16x16.png"),
        (32, "icon_16x16@2x.png"),
        (32, "icon_32x32.png"),
        (64, "icon_32x32@2x.png"),
        (128, "icon_128x128.png"),
        (256, "icon_128x128@2x.png"),
        (256, "icon_256x256.png"),
        (512, "icon_256x256@2x.png"),
        (512, "icon_512x512.png"),
        (1024, "icon_512x512@2x.png"),
    )
    for px, fname in sizes:
        run("sips", "-z", str(px), str(px), str(src_png), "--out", str(iconset / fname))
    run("iconutil", "-c", "icns", str(iconset), "-o", str(dst_icns))


def macos(work, out, source, core_spec=None, explicit_core_spec=False):
    dmg_root = work / "dmg-root"
    app_bundle = dmg_root / "Qzyrium - Clash (Blaze).app"
    contents = app_bundle / "Contents"
    macos_dir = contents / "MacOS"
    res_dir = contents / "Resources"
    res_dir.mkdir(parents=True, exist_ok=True)
    bundle(macos_dir, source, core_spec=core_spec, explicit_core_spec=explicit_core_spec)
    (contents / "Info.plist").write_text(render_macos_info_plist(VERSION), encoding="utf-8")
    build_macos_icns(work, ROOT / "resources/icon.png", res_dir / "AppIcon.icns")
    run("codesign", "--force", "--deep", "--sign", "-", str(app_bundle))
    (dmg_root / "Applications").symlink_to("/Applications")
    dmg_path = out / (NAME + ".dmg")
    run(
        "hdiutil", "create",
        "-volname", "Qzyrium - Clash (Blaze)",
        "-srcfolder", str(dmg_root),
        "-ov",
        "-format", "UDZO",
        str(dmg_path),
    )
    print("Verified", dmg_path.name, flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("command", choices=["prepare", "version", "package"])
    parser.add_argument("--tag", default=os.environ.get("RELEASE_TAG"))
    parser.add_argument("--dest", type=Path, default=ROOT / "resources")
    parser.add_argument("--mihomo", type=Path, default=os.environ.get("MIHOMO_BINARY"),
                        help="Trusted local Mihomo-compatible executable for this build")
    parser.add_argument("--core-preset", default=os.environ.get("CORE_PRESET"),
                        help="Core preset from scripts/resources.lock.json (e.g. mihomo, prizrak)")
    parser.add_argument("--core-repo", default=os.environ.get("CORE_REPO"),
                        help="Override GitHub repository for core download (owner/repo)")
    parser.add_argument("--core-prefix", default=os.environ.get("CORE_PREFIX"),
                        help="Override release asset prefix (e.g. mihomo, prizrak-core)")
    parser.add_argument("--core-tag", default=os.environ.get("CORE_TAG"),
                        help="Override release tag (default: latest)")
    args = parser.parse_args()
    explicit_core_spec = any((args.core_preset, args.core_repo, args.core_prefix, args.core_tag))
    core_spec = resolve_core_spec(args.core_preset, args.core_repo, args.core_prefix, args.core_tag)
    if args.command == "prepare":
        prepare(args.dest, args.mihomo, core_spec, explicit_core_spec=explicit_core_spec)
        return
    verify_desktop_crate_versions()
    expected_tags = (f"desktop-v{VERSION}", f"v{VERSION}")
    if args.tag not in expected_tags:
        parser.error(f"Expected tag desktop-v{VERSION} (or legacy v{VERSION}), got {args.tag!r}")
    if args.command == "version":
        print(VERSION)
        return
    supported_arches = ("amd64", "x86_64", "arm64", "aarch64") if OS == "darwin" else ("amd64", "x86_64")
    if MACHINE not in supported_arches:
        parser.error(f"Unsupported build host architecture {MACHINE!r} for {OS}")
    out = ROOT / "dist" / OS / VERSION
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        work = Path(tmp)
        stage = work / "assets"
        stage.mkdir()
        if OS == "windows":
            windows(work, stage, args.mihomo, core_spec=core_spec, explicit_core_spec=explicit_core_spec)
        elif OS == "linux":
            linux(work, stage, args.mihomo, core_spec=core_spec, explicit_core_spec=explicit_core_spec)
        elif OS == "darwin":
            macos(work, stage, args.mihomo, core_spec=core_spec, explicit_core_spec=explicit_core_spec)
        else:
            raise ValueError(f"Unsupported desktop packaging host OS: {OS}")
        files = sorted(stage.iterdir())
        if not files or any(f.stat().st_size < 1_000_000 for f in files):
            raise ValueError("Missing or incomplete release assets")
        sums = stage / f"SHA256SUMS-{OS}"
        sums.write_text("".join(f"{digest(f)}  {f.name}\n" for f in files), encoding="utf-8", newline="\n")
        for file in [*files, sums]:
            file.replace(out / file.name)
    print(out)


if __name__ == "__main__":
    main()
