#!/usr/bin/env bash
# Build script for Android targets
# Usage: ./build-android.sh [--release]

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUST_DIR="$SCRIPT_DIR"
TARGETS=("aarch64-linux-android" "armv7-linux-androideabi" "i686-linux-android" "x86_64-linux-android")
BUILD_MODE="--release"

# Parse arguments
for arg in "$@"; do
    case $arg in
        --debug)
            BUILD_MODE=""
            shift
            ;;
        --release)
            BUILD_MODE="--release"
            shift
            ;;
    esac
done

echo "Building hbook-jni for Android targets: ${TARGETS[*]}"
echo "Build mode: $BUILD_MODE"

cd "$RUST_DIR"

# Check if cargo is available
if ! command -v cargo &> /dev/null; then
    echo "Error: cargo not found. Please install Rust toolchain."
    exit 1
fi

# Add Android targets if not already added
for target in "${TARGETS[@]}"; do
    if ! rustup target list --installed | grep -q "^$target$"; then
        echo "Adding target: $target"
        rustup target add "$target"
    fi
done

# Build for each target
for target in "${TARGETS[@]}"; do
    echo "Building for $target..."
    cargo build $BUILD_MODE --target "$target" -p hbook-jni
done

# Copy to jniLibs
JNI_LIBS_DIR="$SCRIPT_DIR/../app/src/main/jniLibs"
echo "Copying libraries to $JNI_LIBS_DIR"

mkdir -p "$JNI_LIBS_DIR/arm64-v8a"
mkdir -p "$JNI_LIBS_DIR/armeabi-v7a"
mkdir -p "$JNI_LIBS_DIR/x86"
mkdir -p "$JNI_LIBS_DIR/x86_64"

cp "$RUST_DIR/target/aarch64-linux-android/release/libhbook_jni.so" "$JNI_LIBS_DIR/arm64-v8a/" 2>/dev/null || \
cp "$RUST_DIR/target/aarch64-linux-android/debug/libhbook_jni.so" "$JNI_LIBS_DIR/arm64-v8a/"

cp "$RUST_DIR/target/armv7-linux-androideabi/release/libhbook_jni.so" "$JNI_LIBS_DIR/armeabi-v7a/" 2>/dev/null || \
cp "$RUST_DIR/target/armv7-linux-androideabi/debug/libhbook_jni.so" "$JNI_LIBS_DIR/armeabi-v7a/"

cp "$RUST_DIR/target/i686-linux-android/release/libhbook_jni.so" "$JNI_LIBS_DIR/x86/" 2>/dev/null || \
cp "$RUST_DIR/target/i686-linux-android/debug/libhbook_jni.so" "$JNI_LIBS_DIR/x86/"

cp "$RUST_DIR/target/x86_64-linux-android/release/libhbook_jni.so" "$JNI_LIBS_DIR/x86_64/" 2>/dev/null || \
cp "$RUST_DIR/target/x86_64-linux-android/debug/libhbook_jni.so" "$JNI_LIBS_DIR/x86_64/"

echo "Build complete! Libraries copied to jniLibs"
ls -la "$JNI_LIBS_DIR"/*