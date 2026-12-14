"""Build and smoke-test Blazing packages with Python 3.11+ and the native toolchain."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile
import tarfile
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parents[1]
OS = platform.system().lower()
EXT = ".exe" if OS == "windows" else ""
LOCK = json.loads((ROOT / "scripts/resources.lock.json").read_text())
VERSION = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
NAME = f"Qzyrium-clash-Blazing_{VERSION}_x64"
APP = "qzyrium-vpn" + EXT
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
            "--max-time", "180", "--proto", "=https", "-o", path, url)
        if digest(path) != expected:
            raise ValueError(f"SHA-256 mismatch: {url}")
        return path.read_bytes()


def prepare(dest):
    core = LOCK["mihomo"]["targets"][OS]
    entries = [(Path("sidecar") / CORE, core)]
    entries.extend((Path("files") / g["name"], g) for g in LOCK["geodata"]["files"])
    for rel, item in entries:
        target = dest / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        expected = item["sha256"]
        if not target.exists():
            local = ROOT / "resources" / rel
            if local.is_file() and digest(local) == expected:
                data = local.read_bytes()
            elif "archiveSha256" in item:
                archive = fetch(item["url"], item["archiveSha256"])
                if OS == "windows":
                    with zipfile.ZipFile(io.BytesIO(archive)) as z:
                        exe, = [file for file in z.namelist() if file.endswith(".exe")]
                        data = z.read(exe)
                else:
                    data = gzip.decompress(archive)
            else:
                data = fetch(item["url"], expected)
            if hashlib.sha256(data).hexdigest() != expected:
                raise ValueError(f"Invalid payload: {rel}")
            with target.open("xb") as stream:
                stream.write(data)
        if digest(target) != expected:
            raise ValueError(f"Unexpected existing {target}. Move it aside before preparing CI resources.")
        if rel.name == CORE:
            target.chmod(0o755)
        print("Verified", rel)


def bundle(dest):
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version=1", "--no-deps"], cwd=ROOT))
    binary = Path(meta["target_directory"]) / "release" / APP
    dest.mkdir(parents=True, exist_ok=True)
    shutil.copy2(binary, dest / APP)
    prepare(dest / "resources")
    notices = dest / "licenses"
    shutil.copytree(ROOT / "resources/licenses", notices)
    shutil.copyfile(ROOT / "LICENSE", notices / "GPL-3.0")
    for name in ("NOTICE.txt", "LICENSE-GRAPHICS"):
        shutil.copyfile(ROOT / "crates/qzyrium-gpui/assets/flags" / name, notices / ("Twemoji-" + name))
    run(dest / APP, "--check-bundle", cwd=dest, timeout=30)
    binary = dest / "resources/sidecar" / CORE
    version = subprocess.check_output([binary, "-v"], cwd=dest, timeout=30, text=True)
    if LOCK["mihomo"]["version"] not in version:
        raise ValueError(f"Unexpected Mihomo version: {version}")
    with tempfile.TemporaryDirectory() as work:
        config = Path(work) / "check.yaml"
        config.write_text("proxies: []\nrules:\n  - MATCH,DIRECT\n", encoding="utf-8")
        run(binary, "-t", "-d", work, "-f", config, cwd=work, timeout=30)


def windows(work, out):
    payload = work / "payload"
    bundle(payload)
    nsis = os.environ.get("MAKENSIS") or shutil.which("makensis") or r"C:\Program Files (x86)\NSIS\makensis.exe"
    def build(kind):
        target = out / (NAME + ("_setup" if kind == "setup" else "") + ".exe")
        run(nsis, "/V2", f"/DVERSION={VERSION}", f"/DPAYLOAD={payload}",
            f"/DOUTPUT={target}", f"/D{kind.upper()}", ROOT / "scripts/windows.nsi")
        # This switch extracts the actual packaged payload into a temporary directory.
        run(target, "/CHECKBUNDLE", timeout=120)
        print("Verified", target.name, flush=True)

    with ThreadPoolExecutor(max_workers=2) as pool:
        list(pool.map(build, ("portable", "setup")))


def linux(work, out):
    root = work / "root"
    payload = root / "opt/qzyrium-blazing"
    bundle(payload)
    slug = "qzyrium-blazing"
    desktop = root / f"usr/share/applications/{slug}.desktop"
    desktop.parent.mkdir(parents=True)
    desktop.write_text(
        "[Desktop Entry]\nType=Application\nName=Qzyrium-clash Blazing\n"
        f"Exec={slug} %u\nIcon={slug}\nCategories=Network;\nTerminal=false\n"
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
    (deb / "DEBIAN/control").write_text(
        f"Package: {slug}\nVersion: {VERSION.replace('-', '~')}\nArchitecture: amd64\n"
        "Maintainer: MISQZY <npershutov@gmail.com>\nDescription: Qzyrium VPN desktop client\n"
        "Depends: libgtk-3-0, libxkbcommon-x11-0, libvulkan1, libwayland-client0, libxcb1\n"
    )
    run("dpkg-deb", "--root-owner-group", "--build", deb, out / (NAME + ".deb"))
    spec = work / "blazing.spec"
    spec.write_text(f"""Name: {slug}
Version: {VERSION.replace('-', '~')}
Release: 1
Summary: Qzyrium VPN desktop client
License: GPL-3.0-only
%global debug_package %{{nil}}
%global __os_install_post %{{nil}}
%description
Qzyrium-clash Blazing
%install
mkdir -p "%{{buildroot}}"
cp -a "{root}/." "%{{buildroot}}/"
%files
/opt/qzyrium-blazing
/usr/bin/{slug}
/usr/share/applications/{slug}.desktop
/usr/share/pixmaps/{slug}.png
""")
    run("rpmbuild", "-bb", "--define", f"_topdir {work}/rpm", spec)
    rpm, = (work / "rpm/RPMS").glob("*/*.rpm")
    shutil.copyfile(rpm, out / (NAME + ".rpm"))

    # A type 2 AppImage is a runtime followed by the AppDir squashfs.
    shutil.copyfile(icon, root / icon.name)
    shutil.copyfile(desktop, root / desktop.name)
    (root / "AppRun").symlink_to("opt/qzyrium-blazing/qzyrium-vpn")
    runtime = fetch("https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64",
                    "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d")
    image = out / (NAME + ".AppImage")
    run("mksquashfs", root, image, "-noappend", "-all-root", "-offset", str(len(runtime)))
    with image.open("r+b") as stream:
        stream.write(runtime)
    image.chmod(0o755)
    run(image, "--appimage-extract-and-run", "--check-bundle", cwd=work, timeout=120)
    run("dpkg-deb", "--info", out / (NAME + ".deb"))
    run("rpm", "-qpl", out / (NAME + ".rpm"))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("command", choices=["prepare", "version", "package"])
    parser.add_argument("--tag", default=os.environ.get("RELEASE_TAG"))
    parser.add_argument("--dest", type=Path, default=ROOT / "resources")
    args = parser.parse_args()
    if args.command == "prepare":
        prepare(args.dest)
        return
    if args.tag != "v" + VERSION:
        parser.error(f"Expected tag v{VERSION}, got {args.tag!r}")
    if args.command == "version":
        print(VERSION)
        return
    if platform.machine().lower() not in ("amd64", "x86_64"):
        parser.error("Packages require an x64 build host")
    out = ROOT / "dist" / OS / VERSION
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        work = Path(tmp)
        stage = work / "assets"
        stage.mkdir()
        (windows if OS == "windows" else linux)(work, stage)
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
