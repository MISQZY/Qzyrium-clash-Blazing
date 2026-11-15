# Qzyrium-clash (Rust & Tauri 2.0 Edition)

A high-performance, lightweight cross-platform desktop client for Mihomo / Clash, rewritten with a native Rust backend and Tauri 2.0.

## Overview

- **Core & Backend:** Pure Rust runtime built with Tokio, managing Mihomo process supervisor, REST/WebSocket API client, profile parser, and native OS integrations (WinINet, elevation, autostart).
- **Interface:** React 19 with Tailwind CSS, Lucide icons, CodeMirror YAML editor with diff support, and interactive 3D WebGL globe.
- **Resource Footprint:** Ultra-low resident memory usage (~35-65 MiB) and fast cold start.

## Tech Stack

- **Backend:** Rust, Tauri 2.0, Tokio, reqwest, serde, windows-rs
- **Frontend:** React 19, TypeScript, Vite, Tailwind CSS, Lucide React, Radix UI, Cobe WebGL
