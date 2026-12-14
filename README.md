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
```

The resource step checks the archive, executable and geodata against
[`scripts/resources.lock.json`](scripts/resources.lock.json). It leaves mismatched local
files untouched. Use `--dest target/verified-resources` to prepare a separate copy.
The desktop lifecycle test expects the default `resources/sidecar` location.

## Packaging and CI

Run `python scripts/release.py package --tag v0.1.0` after building, replacing the tag
with the current workspace version prefixed by `v`. The output is under
`dist/<platform>/<version>/`. Packaging checks the bundled resources without opening
the VPN interface or changing system proxy settings.

- Windows x64 requires NSIS 3. Set `MAKENSIS` to its executable if necessary.
  The per-user installer and the portable EXE include Mihomo and geodata.
  Portable mode extracts to a temporary directory and still uses the normal application
  data directory. Use the installed build for autostart.
- Linux x64 packaging requires `dpkg-deb`, `rpmbuild` and `mksquashfs`. It produces
  AppImage, deb, rpm and tar.gz packages. Linux support is experimental. Use the local
  proxy port. Windows system proxy control, elevation, tray and autostart are unavailable.

Pushes and pull requests run Rust checks and tests, including a real Mihomo lifecycle
test. Windows also captures the GPUI pages in Russian and English. Formatting differences
are reported without blocking CI. Push a version tag matching Cargo.toml to package
and publish. To retry an existing tag, run CI from main with the `release_tag` input.
An empty input runs checks only. Both platforms must pass before GitHub Release creation.
Tags such as `v0.1.0-beta.1` create prereleases.
