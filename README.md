# Qzyrium-clash Blazing

Native Rust and GPUI desktop client for Mihomo (Clash.Meta), based on Qzyrium-clash Classic.

## Architecture Overview

```
                    +-------------------------------------------------+
                    |      qzyrium-gpui (Native GPU-Accelerated UI)   |
                    |  GPUI + gpui-component | Themes | 3D Globe |    |
                    |  Dashboard, Proxies, Profiles, Connections,     |
                    |  Rules, ProfileConfig, Logs, Settings, Tour     |
                    +-------------------------------------------------+
                                            |
                                            v
+---------------------------------------------------------------------------------+
|                                  qzyrium-core                                   |
|  - ActiveConfigBuilder (full Mihomo synthesis: TUN, DNS, Sniffer, Resources)    |
|  - RuleEditor & Validator (33 Mihomo rule types, non-destructive overrides)     |
|  - Subscription Client & Converter (VLESS/VMess/Trojan/SS/SSR/Hy1-2/TUIC/WG)    |
|  - ProfileManager (remote metadata, HWID, proxy updates, atomic persistence)    |
|  - MihomoApiClient (REST & WebSocket streams, TrafficAccounting, delay tests)   |
|  - GeoIP & Globe Route Resolver (Country.mmdb + multi-hop chains)               |
|  - ServiceCheck, Backup/Restore, Diagnostics, Core/App Updates, Themes & i18n   |
+---------------------------------------------------------------------------------+
               |                                                |
               v                                                v
+--------------------------------------+      +-----------------------------------+
|      qzyrium-desktop (OS Host)       |      |     qzyrium-mobile (FFI / JNI)    |
|  - Mihomo Supervisor + Job Objects   |      |  - Android JNI (VpnService)       |
|  - WinINet SysProxy + Local PAC HTTP |      |  - iOS C-ABI (NetworkExtension)   |
|  - UAC Elevation, Autostart, Hotkeys |      +-----------------------------------+
|  - Native Tray + TrayPopup, FileLog  |
+--------------------------------------+
```

## Workspace Crates

| Crate | Role |
| :--- | :--- |
| **`crates/qzyrium-core`** | Platform-agnostic VPN domain engine, config synthesis, rule editor, subscription converter, GeoIP, backup/diagnostics, updater |
| **`crates/qzyrium-service`** | Privileged Windows TUN helper service (`QzyriumTunService`) managing elevated Mihomo execution and IPC |
| **`crates/qzyrium-gpui`** | Native GPUI interface with full light/dark/custom OKLCH themes, localization (`en`/`ru` + custom packs), 3D interactive globe, YAML/Diff editors |
| **`crates/qzyrium-desktop`** | Desktop host, Mihomo sidecar lifecycle, Job Objects, System Proxy & PAC server, UAC elevation, global shortcuts, autostart, system tray |
| **`crates/qzyrium-mobile`** | FFI & JNI bindings for mobile targets |

## Building and testing

Use stable Rust, Python 3.11 or later and curl on an x64 host. On Windows, install
the MSVC C++ build tools and Windows SDK. On Ubuntu, install the packages listed in
the Linux desktop dependencies step of [.github/workflows/ci.yml](.github/workflows/ci.yml).

```bash
python scripts/release.py prepare
cargo test --locked --workspace
cargo build --release --locked -p qzyrium-desktop --bin qzyrium-vpn
# On Windows, also build the TUN helper service binary bundled by release packaging:
cargo build --release --locked -p qzyrium-service --bin qzyrium-service
```

Both commands `prepare` and `package` accept a trusted local executable through
`--mihomo PATH` or `MIHOMO_BINARY`. Otherwise they use the local core in
`resources/sidecar`. When no local core is present, they fetch the latest stable
Mihomo release for x64 and verify its archive against the published SHA-256 digest.
The build reports the actual binary version and hash. Geodata checksums are in
[`scripts/resources.lock.json`](scripts/resources.lock.json).
Use `--dest target/verified-resources` to prepare a separate copy.
The desktop lifecycle test expects the default `resources/sidecar` location.

## Packaging and CI

Platform versions and releases are decoupled so Desktop and Mobile can ship on independent schedules:

- **Desktop (Windows + Linux + macOS):** version lives in [`crates/qzyrium-desktop/Cargo.toml`](crates/qzyrium-desktop/Cargo.toml).
  Run `python scripts/release.py package --tag desktop-v0.2.0` after building (legacy `v0.2.0` tags are also accepted for backwards compatibility). Output is under `dist/<platform>/<version>/`.
  Push a tag `desktop-vX.Y.Z` (or `vX.Y.Z`) to trigger [`.github/workflows/release-desktop.yml`](.github/workflows/release-desktop.yml).
- **Android & Android TV:** version lives in [`android/app/build.gradle.kts`](android/app/build.gradle.kts) (`versionName` / `versionCode`).
  Verify the tag locally with `python scripts/build-android.py --check-tag android-v0.1.0`.
  Push a tag `android-vX.Y.Z` to trigger [`.github/workflows/release-android.yml`](.github/workflows/release-android.yml).

- Windows x64 requires NSIS 3. Set `MAKENSIS` to its executable if necessary.
  The per-user installer and the portable EXE include Mihomo and geodata.
  Portable mode extracts to a temporary directory and still uses the normal application
  data directory. Use the installed build for autostart.
- Linux x64 packaging requires `dpkg-deb`, `rpmbuild` and `mksquashfs`. It produces
  AppImage, deb, rpm and tar.gz packages. Linux support is experimental. Use the local
  proxy port. Windows system proxy control, elevation, tray and autostart are unavailable.
- macOS packaging (x64 or arm64 host) uses `sips`, `iconutil`, `codesign` (ad-hoc
  signature), and `hdiutil` to produce a `.dmg` disk image containing
  `Qzyrium - Clash (Blaze).app` and an `Applications` symlink.

Pushes and pull requests run [`.github/workflows/ci.yml`](.github/workflows/ci.yml) (Rust checks, workspace tests including a real Mihomo lifecycle test, GPUI page captures on Windows, and an Android debug APK build). Formatting differences are reported without blocking CI. To retry an existing release tag, dispatch the corresponding platform release workflow from `main` with the `release_tag` input. Tags with a prerelease suffix such as `desktop-v0.2.0-beta.1` or `android-v0.7.1-rc.1` create prereleases.
