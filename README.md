<div align="center">
  <h3>
    <a href="README.md">EN</a> |
    <a href="README-RU.md">RU</a>
  </h3>
</div>

<div align="center">
  <a href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases">
    <img src="resources/icon.png" alt="Qzyrium-clash Blazing" width="170">
  </a>
</div>

<div align="center">
  <a href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases"><img src="https://img.shields.io/badge/Windows-x64-0078D4?style=for-the-badge" alt="Windows x64"></a>
  <a href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases"><img src="https://img.shields.io/badge/macOS-x64%20%7C%20arm64-24292F?style=for-the-badge" alt="macOS x64/arm64"></a>
  <a href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases"><img src="https://img.shields.io/badge/Linux-x64-E95420?style=for-the-badge" alt="Linux x64"></a>
  <a href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases"><img src="https://img.shields.io/badge/Android-7.0%2B-3DDC84?style=for-the-badge" alt="Android 7.0+"></a>
  <a href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases"><img src="https://img.shields.io/badge/Android_TV-Leanback-1A73E8?style=for-the-badge" alt="Android TV"></a>
  <a href="#-android-android-tv--ios"><img src="https://img.shields.io/badge/iOS-FFI%20%2F%20Swift_(WIP)-555555?style=for-the-badge" alt="iOS FFI/Swift"></a>

  <h1>Qzyrium-clash Blazing – Native Mihomo Client Under Your Control!</h1>

  <a href="https://github.com/zed-industries/zed"><img src="https://img.shields.io/badge/Rust_%2B_GPUI-Native_UI-10B981?style=for-the-badge" alt="Rust + GPUI"></a>
  <a href="https://developer.android.com/compose"><img src="https://img.shields.io/badge/Kotlin_%2B_Compose-Material_3-7F52FF?style=for-the-badge" alt="Kotlin + Compose"></a>
  <a href="https://github.com/MetaCubeX/mihomo"><img src="https://img.shields.io/badge/Mihomo-Clash.Meta-2563EB?style=for-the-badge" alt="Mihomo (Clash.Meta)"></a>
  <a href="https://github.com/legiz-ru/Prizrak-Core"><img src="https://img.shields.io/badge/Prizrak--Core-Supported-8B5CF6?style=for-the-badge" alt="Prizrak-Core"></a>
  <a href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases"><img src="https://img.shields.io/badge/Releases-Download-059669?style=for-the-badge" alt="Releases"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0-1E88E5?style=for-the-badge" alt="GPL-3.0 License"></a>
</div>

## What Is Qzyrium-clash Blazing?

**Qzyrium-clash Blazing** is a cross-platform, native **Mihomo (Clash.Meta)** client built on a single shared Rust engine (`qzyrium-core`). On desktop it renders a GPU-accelerated **Rust + GPUI** interface with zero Electron or WebView overhead; on mobile it ships a **Kotlin + Jetpack Compose** APK adaptive for Android phones, tablets, and Android TV (plus an iOS Swift `NetworkExtension` bridge in progress).

It is the next-generation native successor to the Electron-based [Qzyrium-clash Classic](https://github.com/MISQZY/Qzyrium-clash) — keeping clean defaults for quick setup while giving power users deep control over routing, rules, TUN networking, DNS, themes, and cores.

### Why Qzyrium-clash Blazing instead of Electron / WebView clients?

| Feature | Qzyrium-clash Blazing | Typical Electron / WebView client |
|---|:---:|:---:|
| Native GPU-accelerated Rust + GPUI desktop UI (zero Chromium/WebView) | ✅ | ❌ (bundled browser runtime) |
| Single shared Rust core (`qzyrium-core`) for Desktop, Android, Android TV & iOS FFI | ✅ | ❌ (separate codebases) |
| Privileged Windows TUN helper service (`QzyriumTunService`) — TUN without elevating the UI | ✅ | ⚠️ (often requires admin UI) |
| Dual non-root Android TUN engine: Direct Mihomo TUN FD (`mixed`/`system`/`gvisor`) + automatic `hev-socks5-tunnel` fallback | ✅ | ❌ |
| Adaptive single APK for Phones, Tablets & Android TV (Leanback D-Pad + Wi-Fi Web Import) | ✅ | ❌ (separate or phone-only UI) |
| Interactive 3D Globe with live multi-hop tunnel routes & theme-normalized OKLCH colors | ✅ | ❌ |
| Visual Rule Editor (34 Mihomo rule types, non-destructive overrides, `.mrs` inspector, live matcher) | ✅ | ⚠️ (raw YAML only) |
| Built-in Geo-Unlock / Service Check (Netflix, YouTube Premium, ChatGPT, Gemini, Claude, TikTok, etc.) | ✅ | ❌ |
| Pluggable core channels (Mihomo Stable/Alpha, Prizrak-Core, Custom GitHub repo, Local binary) with SHA-256 verification | ✅ | ⚠️ (single pinned core) |
| Cross-platform **AES-256-GCM** + PBKDF2-HMAC-SHA256 (600k iterations) encrypted backups | ✅ | ❌ |
| Crash-safe System Proxy & PAC recovery journal (WinINet / `networksetup` / GNOME & KDE) | ✅ | ⚠️ (can leave stale proxy) |
| Open source (**GPL-3.0**) & zero Google Play Services required on Android | ✅ | ⚠️ |

### Benchmarks: Classic vs Blazing

<div align="center">
  <img src=".github/assets/benchmark-en.png" alt="Qzyrium-clash Classic vs Blazing Benchmark" width="100%">
</div>

### Supported Platforms

| Platform | Requirements | Distribution |
|---|---|---|
| **Windows** | Windows 10/11 x64 | NSIS per-user installer + portable `.exe` (includes Mihomo, geodata & `qzyrium-service`) |
| **macOS** | x64 / arm64 | `.dmg` disk image (`Qzyrium - Clash (Blaze).app`, ad-hoc signed) |
| **Linux** *(experimental)* | x64 (X11 / Wayland) | `AppImage`, `.deb`, `.rpm`, `.tar.gz` |
| **Android & Android TV** | Android 7.0+ (API 24) | Signed per-ABI (`arm64-v8a`, `armeabi-v7a`, `x86_64`) & `universal` APKs (v2 + v3 signing) |
| **iOS** *(WIP)* | macOS + Xcode 15+ | `QzyriumCore.xcframework` + Swift `NetworkExtension` bridge |

---

## 🏗️ Architecture Overview

<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/architecture-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset=".github/assets/architecture-light.svg">
    <img src=".github/assets/architecture-light.svg" alt="Qzyrium-clash Blazing System Architecture" width="100%">
  </picture>
</div>

### Workspace Crates & Modules

| Module | Role |
| :--- | :--- |
| **[`crates/qzyrium-core`](crates/qzyrium-core/Cargo.toml)** | Platform-agnostic Rust engine (`no-default-features` ready): config synthesis (`ActiveConfigBuilder`), subscription & URI converter, `ProfileManager`, visual rule editor & `.mrs` inspector, `MihomoApiClient`, GeoIP/globe route resolver, `ServiceCheck`, OKLCH theme palette engine, encrypted backups, diagnostics, and SHA-256 verified updaters |
| **[`crates/qzyrium-service`](crates/qzyrium-service/Cargo.toml)** | Privileged Windows TUN helper service (`QzyriumTunService`) managing elevated Mihomo execution over Named Pipe IPC with owner SID ACLs, revision checks, and SHA-256 binary verification |
| **[`crates/qzyrium-gpui`](crates/qzyrium-gpui/Cargo.toml)** | Native GPU-accelerated GPUI desktop interface (`gpui-pre` + `gpui-component`), 3D interactive globe, OKLCH light/dark/custom themes, `en`/`ru` + custom localization packs, YAML/Diff editors, onboarding tour & What's New |
| **[`crates/qzyrium-desktop`](crates/qzyrium-desktop/Cargo.toml)** | Desktop OS host: Mihomo sidecar supervisor & Windows Job Objects, crash-safe System Proxy & local PAC HTTP server, UAC elevation handoff, single-instance guard, URI deep links, global hotkeys, autostart, native tray + compact GPUI tray popup, file logger, and portable self-updater |
| **[`crates/qzyrium-mobile`](crates/qzyrium-mobile/Cargo.toml)** | Native FFI & JNI bridge (`cdylib`, `staticlib`, `rlib`) exposing `qzyrium-core` with panic-unwinding guards (`mobile-release` profile) for Android (`libqzyrium_mobile.so`) and iOS (`QzyriumCore.xcframework`) |
| **[`android/`](android/app/build.gradle.kts)** | Adaptive Kotlin + Jetpack Compose (Material 3) app for Android phones, tablets, and Android TV (Leanback D-Pad), hosting `QzyriumVpnService`, Direct Mihomo TUN FD / `hev-socks5-tunnel`, CameraX + ZXing QR scanner, and TV Wi-Fi Web Import |
| **`ios/`** | Swift `NetworkExtension` bridge (`PacketTunnelProvider.swift`, `QzyriumNativeBridge.swift`) consuming `QzyriumCore.xcframework` |

---

## 🌐 Native GPUI Interface & 3D Globe

- **Full-featured desktop views**: **Dashboard (Home)**, **Proxy Groups**, **Profiles** (with YAML editor, Diff viewer, Rule Editor, and QR dialogs), **Connections** (live search, grouping, process icons, quick rules), **Rules** (visual editor, live matcher, split dialog), **Logs** (incremental filtering decoupled from UI backpressure), **Profile Config** (DNS, Sniffer, Resources), and **Settings Hub** (General, Network, System Proxy, TUN, Mihomo, Shortcuts, Theme/Locale Packs).
- **Interactive 3D Globe**: Renders land geometry and live multi-hop tunnel arcs with `country.mmdb` lookup, theme-normalized OKLCH route colors, and on-demand live session traffic graph tooltip on the dashboard.
- **Compact Tray Popup**: Native OS tray integration with a fast GPUI popup featuring status indicators, icon switches, routing/mode toggles, profile/node selection, and quick actions.
- **OKLCH Theme Engine & Custom Backgrounds**: Automatic WCAG contrast enforcement across all built-in and custom JSON theme packs, plus sanitized/cropped custom background images.
- **Localization & Onboarding**: Built-in English and Russian locales with hot-loadable custom localization packs, interactive first-run tour, and What's New dialog.

## 🔗 Supported Protocols, Subscriptions & Deep Links

`qzyrium-core` parses Clash/Mihomo YAML profiles, remote subscriptions (with traffic/expiry headers, HWID support, and proxy-routed updates), QR codes, manual URI imports, and individual proxy links across **12 protocol families**:

| Protocol | URI Scheme(s) | Notes |
|---|---|---|
| **VLESS** | `vless://` | Reality, XTLS Vision, TLS, WS, gRPC, HTTPUpgrade, XHTTP |
| **VMess** | `vmess://` | Standard base64 JSON format with TLS & transport options |
| **Trojan** | `trojan://` | TLS, SNI, ALPN, WebSocket & gRPC |
| **Shadowsocks** | `ss://` | SIP002 & legacy base64 formats |
| **ShadowsocksR** | `ssr://` | Base64 SSR format with obfs/protocol fields |
| **Hysteria 2** | `hysteria2://`, `hy2://` | Supports port hopping ranges (`mport` / multi-port syntax) |
| **Hysteria 1** | `hysteria://` | Auth, bandwidth hints, ALPN & TLS options |
| **TUIC** | `tuic://` | UUID/password auth, congestion control & ALPN |
| **WireGuard** | `wireguard://`, `wg://` | Keys, addresses, MTU, peers & reserved bytes |
| **Snell** | `snell://` | PSK, version & obfs parameters |
| **SOCKS5** | `socks://`, `socks5://`, `socks5h://` | Optional username/password authentication |
| **HTTP / HTTPS** | `http://`, `https://` | Optional TLS and basic authentication |

**Registered deep-link schemes** (desktop per-user registration):
`clash://` · `clash-meta://` · `clashmeta://` · `qzyrium://` · `mihomo://`

## ⚙️ Privileged TUN, System Proxy & Core Channels

- **Windows TUN Helper (`QzyriumTunService`)**: Runs Mihomo TUN mode safely as a background Windows Service so the desktop UI stays unprivileged. Communicates via Named Pipe IPC (`\\.\pipe\QzyriumTunServiceV1`) protected by owner SID ACLs, revision checks, and SHA-256 verification of the Mihomo executable.
- **Crash-Safe System Proxy & PAC**: Manages system proxy and local PAC HTTP server on **Windows** (WinINet), **macOS** (`networksetup`), and **Linux** (GNOME `gsettings` / KDE `kwriteconfig`). A PID-owned recovery journal ensures the original proxy is restored cleanly without clobbering changes made by other apps or users.
- **Pluggable Core Channels**: Switch between **Mihomo Stable** (`MetaCubeX/mihomo`), **Mihomo Alpha**, **Prizrak-Core** (`legiz-ru/Prizrak-Core`), any **Custom GitHub repo** (`owner/repo`), or a **Local** user-imported binary. Downloads prefer universal compatible builds and verify SHA-256 digests against release checksums or [`scripts/resources.lock.json`](scripts/resources.lock.json).

## 📱 Android, Android TV & iOS

### Android & Android TV (`android/`)
- **One adaptive APK for every screen**:
  - **Phones**: Bottom navigation bar, vertical dashboard sheet, single-column proxy list.
  - **Tablets**: Side `NavigationRail`, two-column dashboard & proxy grids.
  - **Android TV / Google TV**: Leanback launcher & TV banner, D-Pad focused sidebar with overscan margins, 3-column node grid, and built-in **TV Wi-Fi Web Import** server to push subscriptions/URIs straight from your phone browser.
- **Dual Non-Root TUN Engine**:
  - **Default — Direct Mihomo TUN FD**: Official Android Mihomo compiled with `with_gvisor,cmfa` tags, supporting selectable `gvisor` *(default)*, `mixed`, or `system` stacks and controller-verified TUN activation.
  - **Automatic fallback**: Seamlessly falls back to **`hev-socks5-tunnel`** if Direct TUN cannot initialize.
- **Mobile Power Hardening**: Explicit Doze state tracking, mobile-optimized Mihomo config (disabled QUIC sniffing / reduced bbolt writes / tuned Go GC), coalesced reloads, bounded delay tests, and idle tile/updater gating.
- **Everyday Utilities**: Per-app **Split Tunneling**, Quick Settings Tile, Home Screen Widget, boot receiver, pure open-source **CameraX + ZXing** QR scanner (zero Google Play Services), and **7 selectable launcher icons** (`Dark`, `Light`, `Mono Dark`, `Mono Light`, `Sapphire`, `Amethyst`, `Crimson`).

### iOS (`ios/`)
- Static Rust library packaged as `QzyriumCore.xcframework` (arm64 device + arm64/x86_64 simulator) via [`scripts/build-ios.sh`](scripts/build-ios.sh), consumed by Swift `PacketTunnelProvider` / `QzyriumNativeBridge` *(work in progress)*.

## 🔐 Encrypted Backups & Security

- **Cross-Platform Encrypted Backups**: Export and import profiles, settings, custom rules, and overrides between Desktop and Android using **AES-256-GCM** authenticated encryption with **PBKDF2-HMAC-SHA256** (600,000 iterations, random 16-byte salt & 12-byte nonce) powered by `ring`.
- **Integrity & Hardening**: Atomic writes with storage recovery, background image download validation & sanitization, HTTPS-only verified binary/geodata downloads (pinned in [`scripts/resources.lock.json`](scripts/resources.lock.json)), and SSRF-guarded custom mirror URL validation.

---

## 🛠️ Building & Testing

### Desktop (Windows, Linux, macOS)

Requires stable Rust, Python 3.11+, and `curl` on an x64 host (on macOS, x64 or arm64).
- **Windows**: MSVC C++ Build Tools + Windows SDK.
- **Linux**: Packages listed in the *Linux desktop dependencies* step of [`.github/workflows/ci.yml`](.github/workflows/ci.yml).
- **macOS**: Xcode Command Line Tools.

```bash
# Prepare and SHA-256 verify Mihomo and geodata (country.mmdb, geoip.dat, geosite.dat)
python scripts/release.py prepare

# Run workspace tests (including live Mihomo lifecycle test)
cargo test --locked --workspace

# Build release desktop binary
cargo build --release --locked -p qzyrium-desktop --bin qzyrium-vpn

# On Windows, also build the privileged TUN helper service:
cargo build --release --locked -p qzyrium-service --bin qzyrium-service
```

### Android & Android TV

Requires JDK 17+, Android SDK (API 35), Android NDK, `cargo-ndk`, Go 1.26 (for `--build-mihomo-cmfa`), and Rust targets (`aarch64-linux-android`, `armv7-linux-androideabi`, `x86_64-linux-android`):

```bash
python scripts/build-android.py --release --test --lint --fetch-deps --build-mihomo-cmfa --abis arm64-v8a armeabi-v7a x86_64
```

### iOS (`QzyriumCore.xcframework`)

Requires macOS with Xcode 15+ and Rust iOS targets:

```bash
./scripts/build-ios.sh
```

---

## 🙏 Acknowledgments

Qzyrium-clash Blazing is built on these open-source projects:

- 🚀 **[Mihomo (Clash.Meta)](https://github.com/MetaCubeX/mihomo)** – core proxy, routing, DNS & TUN engine
- 👻 **[Prizrak-Core](https://github.com/legiz-ru/Prizrak-Core)** – optional community core channel
- ⚡ **[GPUI](https://github.com/zed-industries/zed)** & **gpui-component** – GPU-accelerated native Rust desktop UI
- 📱 **[Jetpack Compose](https://developer.android.com/compose)**, **CameraX** & **[ZXing](https://github.com/zxing/zxing)** – adaptive Android & Android TV UI with Play-Services-free QR scanning
- 🚇 **[hev-socks5-tunnel](https://github.com/heiher/hev-socks5-tunnel)** – non-root Android TUN fallback engine
- 🔐 **[ring](https://github.com/briansmith/ring)**, **[tokio](https://tokio.rs/)** & **maxminddb** – cryptography, async runtime & GeoIP lookups
- 🌱 **[Qzyrium-clash Classic](https://github.com/MISQZY/Qzyrium-clash)** – the Electron predecessor

And thank you to everyone testing builds, reporting issues, and contributing ⭐

Licensed under the [GNU General Public License v3.0 (GPL-3.0-only)](LICENSE).
