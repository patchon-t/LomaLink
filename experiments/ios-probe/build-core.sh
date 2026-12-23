#!/bin/bash
# คอมไพล์แกนกลาง Rust สำหรับ iPhone และตัวจำลอง แล้วสร้างตัวเชื่อม Swift (ต้องรันบน macOS)
set -euo pipefail
cd "$(dirname "$0")"
out=$PWD/build
rm -rf "$out/swift" "$out/headers" "$out/LomaCore.xcframework"
mkdir -p "$out/headers"
cd ../..
export IPHONEOS_DEPLOYMENT_TARGET=17.0
libs=()
for target in aarch64-apple-ios aarch64-apple-ios-sim; do
    cargo rustc --release -p loma-ffi --lib --crate-type staticlib --target "$target"
    libs+=(-library "target/$target/release/libloma_ffi.a" -headers "$out/headers")
done
cargo build -p loma-ffi --lib
cargo run -q -p loma-ffi --features bindgen --bin uniffi-bindgen -- \
    generate --library target/debug/libloma_ffi.dylib --language swift --no-format --out-dir "$out/swift"
cp "$out/swift/loma_ffiFFI.h" "$out/headers/"
cp "$out/swift/loma_ffiFFI.modulemap" "$out/headers/module.modulemap"
xcodebuild -create-xcframework "${libs[@]}" -output "$out/LomaCore.xcframework"
