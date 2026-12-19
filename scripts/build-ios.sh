#!/usr/bin/env bash
set -euo pipefail

# Build QzyriumCore.xcframework for iOS devices (arm64) and simulators (arm64 + x86_64).
# Requires macOS with Xcode Command Line Tools and Rust iOS targets installed.

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${ROOT_DIR}/ios/Frameworks"
HEADERS_DIR="${ROOT_DIR}/crates/qzyrium-mobile/include"

cd "${ROOT_DIR}"

rustup target add aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios

cargo build --locked -p qzyrium-mobile --profile mobile-release --target aarch64-apple-ios
cargo build --locked -p qzyrium-mobile --profile mobile-release --target aarch64-apple-ios-sim
cargo build --locked -p qzyrium-mobile --profile mobile-release --target x86_64-apple-ios

SIM_FAT_DIR="${ROOT_DIR}/target/ios-sim-universal"
mkdir -p "${SIM_FAT_DIR}" "${OUT_DIR}"

lipo -create \
  "${ROOT_DIR}/target/aarch64-apple-ios-sim/mobile-release/libqzyrium_mobile.a" \
  "${ROOT_DIR}/target/x86_64-apple-ios/mobile-release/libqzyrium_mobile.a" \
  -output "${SIM_FAT_DIR}/libqzyrium_mobile.a"

rm -rf "${OUT_DIR}/QzyriumCore.xcframework"
xcodebuild -create-xcframework \
  -library "${ROOT_DIR}/target/aarch64-apple-ios/mobile-release/libqzyrium_mobile.a" \
  -headers "${HEADERS_DIR}" \
  -library "${SIM_FAT_DIR}/libqzyrium_mobile.a" \
  -headers "${HEADERS_DIR}" \
  -output "${OUT_DIR}/QzyriumCore.xcframework"

echo "Built ${OUT_DIR}/QzyriumCore.xcframework successfully."
