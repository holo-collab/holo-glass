#!/usr/bin/env bash
# Builds the demo's apk: the Rust library for the phone (arm64), then Gradle.
set -euo pipefail
source ~/.cargo/env
export ANDROID_NDK_HOME=$HOME/Android/Sdk/ndk/28.2.13676358
cd /home/debian/holo-glass
# Gradle finds the Android SDK here (the file is not in git).
[ -f demo/android/local.properties ] || echo "sdk.dir=$HOME/Android/Sdk" > demo/android/local.properties
cargo ndk -t arm64-v8a -o demo/android/app/src/main/jniLibs build --release -p holo-glass-demo
cd demo/android
timeout 1200 bash gradlew assembleRelease
ls -la app/build/outputs/apk/release/app-release.apk
