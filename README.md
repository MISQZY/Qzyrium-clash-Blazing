# Qzyrium-clash (Rust & Tauri 2.0 Edition)

A high-performance, lightweight cross-platform desktop client for Mihomo / Clash, rewritten with a native Rust backend and Tauri 2.0.

## Overview

- **Core & Backend:** Pure Rust runtime built with Tokio, managing Mihomo process supervisor, REST/WebSocket API client, profile parser, and native OS integrations (WinINet, elevation, autostart).
- **Interface:** React 19 with Tailwind CSS, Lucide icons, CodeMirror YAML editor with diff support, and interactive 3D WebGL globe.
- **Resource Footprint:** Native backend with a system WebView; native tests record repeatable debug process-tree snapshots, while release memory usage still needs measurement.

## Tech Stack

- **Backend:** Rust, Tauri 2.0, Tokio, reqwest, serde, windows-rs
- **Frontend:** React 19, TypeScript, Vite, Tailwind CSS, Lucide React, Radix UI, Cobe WebGL

## Development and verification

Run `pnpm install`, then `pnpm tauri dev` to start the desktop application. `pnpm dev` starts the frontend server alone; native IPC requires Tauri.

- `pnpm typecheck`: check frontend types.
- `pnpm test:bridge`: check log event shapes, parsing, redaction and listener disposal.
- `pnpm test:rust`: run Rust unit and integration tests, including the real Mihomo lifecycle when the binary is available.
- `pnpm tauri build --debug --no-bundle`: build a desktop executable with embedded frontend assets.
- `pnpm test:native`: run the built Windows executable through WebView2/CDP, exercising navigation, profile import/switching/deletion, subscription conversion, rule validation and application, YAML editing, configuration previews, applying settings to a running core, traffic, logs, restart and shutdown.
- `pnpm test:native:crash`: run the same scenario, then force-kill only the Tauri parent and verify that Mihomo's PID terminates and its controller port is released.

The native test requires Windows, WebView2 and `resources/sidecar/mihomo.exe`. It creates isolated settings and profiles under `artifacts/native-*`, uses temporary ports, leaves system proxy disabled, and saves a screenshot and runtime log. `QZYRIUM_TEST_DATA_DIR` is honored only in debug builds. Release builds use the normal Tauri application data directory.

Native tests also set `QZYRIUM_TEST_INSTANCE_ID` to isolate their single-instance lock from a running development app. The duplicate-launch check shares this test ID. This override requires a debug build and `QZYRIUM_TEST_DATA_DIR`; test launches skip system URL protocol registration.

## Process ownership

On Windows, the host joins a non-inheritable `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` job before native setup. Windows assigns its child processes to the job when they are created; there is no interval between spawning Mihomo and assigning it to a job. The host keeps the job handle for its entire lifetime. Windows closes it even if the parent is terminated without running Rust cleanup, killing remaining children. A job setup failure prevents application startup. See [Windows Job Objects](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects).

The [Tauri single-instance plugin](https://v2.tauri.app/plugin/single-instance/) is registered first: another launch exits before application setup and shows, restores and focuses the existing window. Elevated restart waits for the previous process to finish normal shutdown before acquiring the instance lock. Core starts/stops are serialized, and a new core cannot start while the previous process is still stopping.

Both native scenarios verify exactly one Mihomo process, rejection of a second application instance, restoration of a minimized window, termination of the original core PID and release of its port. Rust tests also force-kill a helper host and wait on an OS handle to its child, and verify restart handover waits for the old owner to exit.

## Migration status

The migration has automated Windows coverage for the native UI, profile and rule editing, subscription conversion, core switching, OS global shortcuts, releasing/recreating the WebView, and normal/crash cleanup. Passing these scenarios is not a claim of complete platform parity. Linux desktop integration and macOS still require native validation; system proxy activation on unsupported platforms returns an explicit error.

## PAC mode and Linux system integration

Flexible system proxying and cross-platform desktop integration support Windows and Linux environments:
- **PAC mode & embedded HTTP server:** In-process asynchronous HTTP PAC server bound to loopback ephemeral ports (`127.0.0.1:0`). Serves valid `application/x-ns-proxy-autoconfig` scripts to OS network stacks with live in-place updating upon configuration changes. Supports custom script templates with token interpolation (`{{host}}`, `{{port}}`, `%mixed-port%`), syntax validation (`FindProxyForURL`), and default bypass rules matching RFC 1918 and local host definitions.
- **Windows PAC integration:** Configures `AutoConfigURL` and WinINet notification events (`InternetSetOptionW`), coordinating atomic rollback snapshots (`system-proxy-recovery.json`) across application restarts and crash recovery.
- **Linux desktop environments:** Automatic detection and configuration of GNOME (`gsettings`) and KDE Plasma (`kwriteconfig5`/`kwriteconfig6` modifying `kioslaverc` with `dbus-send` notification reload signals). Captures schema recovery snapshots before mutation, restoring previous proxy states cleanly upon deactivation or failure.
- **Linux core capabilities & autostart:** Helper utilities for granting raw socket and network binding capabilities to Mihomo binaries (`cap_net_admin,cap_net_bind_service+ep` via `pkexec setcap`), managing standard XDG autostart desktop entries (`~/.config/autostart/qzyrium-clash.desktop`), and flushing system DNS resolver caches (`ipconfig /flushdns` on Windows, `resolvectl flush-caches` on Linux).

## Globe GeoIP resolution and process icons

3D Globe visualization and connection activity inspection provide geographic routing context and process identity:
- **Process icon extraction:** Secure executable icon extraction via Win32 Shell and GDI APIs (`SHGetFileInfoW` + `DrawIconEx`). Renders crisp 32x32 32-bit BMP buffers encoded directly as `data:image/bmp;base64,...` without requiring third-party image encoding crates. Incorporates an in-memory LRU cache of 80 entries and executable resolution traversing `System32`, `LOCALAPPDATA`, Squirrel versioned directories (`app-*`), `ProgramFiles`, and Windows Registry `App Paths`.
- **Security & probe protection:** Enforces strict path validation rejecting UNC network shares, SMB paths (`\\...`, `//...`), Windows device namespaces (`\\?\...`), and null byte injections to prevent remote authentication probing.
- **GeoIP & Globe location assembly:** Assembles origins and active routing hops for the 3D globe visualization. Validates public IP addresses against private (RFC 1918), link-local, multicast, and loopback ranges. Captures origin locations using public IP discovery services (`ipify`, `checkip.amazonaws`) with geo-lookup fallbacks (`ipwho.is`, `ipapi.co`). Maps active connections, proxy endpoints, and active profile servers into responsive geographic nodes.

## Desktop integration: startup, shortcuts, deep links, sleep recovery, and core-only mode

Desktop lifecycle features ensure continuous operation across OS power events, application launches, and system integration points:
- **Startup preferences:** Configurable autostart integration with Windows login items and background cleanup of legacy scheduled tasks (`Qzyrium-clash-Startup-S-*`), plus silent launch to tray with `--silent` or `general.silentStart`.
- **Shortcuts & recording:** Global shortcut dispatch (`showWindow`, `sysProxy`, `tun`, and routing modes) with an interactive recording guard to prevent hotkey collisions during configuration.
- **Deep links:** Windows URL protocol registration for `clash://`, `qzyrium://`, and `mihomo://` with argument extraction, forward and single-instance routing via `event:import-profile`.
- **Power management & sleep recovery:** Tracks core connection state before OS suspend, automatically testing API responsiveness upon wake-up and restarting unresponsive core instances after configurable delays (`reconnectAfterSleep`, `resumeDelaySeconds`). Unexpected core exits trigger bounded restart attempts (`autoRestartCore`, `coreRestartMaxAttempts`).
- **Core-only mode:** Headless operation keeping Mihomo running while the UI window is hidden and released, accessible from tray menu toggles (`coreOnlyMode`) and IPC (`app:enter-core-only`).

## Application/core updates and channel management

Mihomo core management supports dual-channel (`stable` and `alpha`) installation, verification, and transactional switching with a bounded core restart. Candidate binaries undergo pre-flight YAML configuration validation (`-t`) before stopping running instances. File promotions employ write-ahead journals (`installation.json`) with backup copies (`mihomo.backup`) ensuring automatic rollbacks and startup crash recovery. Downloads verify SHA-256 checksums from `checksums.txt` or release metadata with real-time progress events.

Application updates track GitHub releases (`MISQZY/Qzyrium-clash`), performing semantic version comparisons and transient network retry handling. What's New release notes compile changelogs across upgraded releases while filtering maintenance commits, tracking state via persistent `app-version.json` and skipping redundant notifications on fresh installations or downgrades.

## Backup, diagnostics, and file dialogs

Full application backups preserve settings, profile metadata, raw configs, custom rules, runtime recovery states, and tray preferences in a structured v1 JSON format. Staged restores write pending archives with write-ahead journals (`restore-journal.json`) and transactional directory recovery to protect configuration state across crashes and power failures. Obsolete profiles are automatically pruned upon successful restore.

Diagnostic reports compile sanitized configuration details, active core states, process versions, memory metrics, and redacted log archives (`logs/app.log`, `logs/connections.log`) into a compressed zip bundle. Redaction filters scrub sensitive credentials, auth tokens, external IPv4/IPv6 addresses, local system user paths, emails, and provider endpoints before saving. Native OS dialogs (file open/save and folder selection) integrate seamlessly via Tauri dialog APIs with automated test support for end-to-end verification.

## Subscription management and conversion

Subscription downloads enforce SSRF protection, rejecting loopback, multicast, link-local and non-global IP destinations. When updating through the core proxy, destinations are resolved via Mihomo's DNS and forwarded as explicit IP targets to avoid unmonitored local resolver lookups. Device identity (`X-HWID`) is persistent, origin-scoped, and stripped upon cross-origin redirects. Response parsing extracts subscription metadata (provider title, accounting info, icons, announcements, support URLs, and server update intervals).

Profiles support both Clash YAML configurations and raw proxy URI lists (VMess, VLESS, Shadowsocks, Trojan, Hysteria 1/2, TUIC, Snell, WireGuard, SOCKS5, HTTP/HTTPS) and their base64-encoded variants. URIs are converted to Clash YAML configurations with automatic `PROXY` select and `AUTO` latency-test groups, avoiding name collisions with reserved names. Profile updates are serialized per-profile to avoid concurrent mutation, and an asynchronous scheduler handles periodic background updates and startup age-based refreshes while honoring user and provider preferences.

Before changing Windows proxy values, the application atomically saves and flushes a recovery snapshot. Startup restores owned values after a crash, including absent values and changes interrupted by another crash. Proxy activation is restored last. External endpoint/PAC replacements and independently edited bypass values are preserved. An unreadable or corrupt recovery file prevents proxy writes and is retained for investigation. Recovery tests use an isolated registry key and include forced process termination.

Custom rules use the renderer's `type`/`proxy` contract, including legacy Rust field aliases, source occurrences, replacement/deletion, offsets, disabled rules and additional parameters. Mihomo validates candidate configurations before rule saves or raw YAML edits. Invalid user changes remain in the editor with `validationError`; failures in the underlying profile remain fatal. Saving rules, editing YAML or switching the active profile applies the resulting configuration to a running core.


## Runtime services and memory policy

`runtime` owns shared application state, desktop initialization, window recreation and queued deep-link imports. `core/lifecycle` serializes core start/stop/restart/recovery independently of tray presentation. IPC, tray actions and OS shortcuts share settings/proxy services; routing-mode-only changes patch the live core without restarting it. Boot snapshots and standalone proxy status use the same effective-port resolver.

Autostart settings are applied at startup and after saving preferences. Windows silent login launches honor `autoStartAsAdmin` through the normal UAC elevation flow. `autoConnect` and automatic application update checks run in the native host, including when the interface is absent. Windows suspend/resume messages are received by a dedicated hidden native window; other desktop platforms use a clock-gap health-check fallback. Native tests inject suspend/resume notifications without putting the machine to sleep.

Core-only mode destroys the WebView. Tray activation, a show-window shortcut, or a second launch recreates it while preserving Mihomo's PID. `autoReleaseWindow` uses its configured hidden-window delay; otherwise `lowMemoryMode` releases a hidden interface after 30 seconds. Open dialogs/editors, active operations and dirty settings postpone release. Windows memory mode also caps WebView cache sizes; `disableGpu` sets WebView2 browser switches before creating the first WebView. Browser switch changes require restarting the application. WebView2 already isolates GPU work; the obsolete Electron GPU-isolation toggle is hidden.

Core archives stream to a temporary file with incremental SHA-256 verification (128 MiB archive limit). ZIP/GZip extraction runs outside async workers, caps executable output at 256 MiB, and sets executable permissions on Unix. Profile transactions and settings persistence also run outside async worker threads. Invalid profile metadata is preserved and prevents startup/writes instead of being replaced with an empty list.

`pnpm test:native` now saves `measurements.json` alongside its screenshot/log, recording interface startup time, process-tree working/private memory before release, after release and after recreation, plus a short visible-idle CPU sample. These are debug-build observations, not release performance guarantees. `node scripts/verify-native-runtime.cjs --crash --auto-connect --low-memory --silent-start` also checks silent native autoconnect and automatic interface release with memory mode enabled.
