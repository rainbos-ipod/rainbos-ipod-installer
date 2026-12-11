#!/usr/bin/env bash
# Builds the Linux app as a release for x86_64: builds it with Tauri and leaves the AppImage and the .deb in
# build/linux/, named for the version. It needs Tauri's system libraries (see the release workflow). The release
# workflow runs this; the Mac job runs the checks, and CI runs them on Linux.
set -euo pipefail

cd "$(dirname "$0")/.."

target=x86_64-unknown-linux-gnu
names="$(node scripts/release.mjs names "$target")"
appimage_name="$(sed -n 1p <<<"$names")"
deb_name="$(sed -n 2p <<<"$names")"

echo "== Building for $target"
npx tauri build --target "$target" --bundles appimage,deb -- --locked

bundle="src-tauri/target/$target/release/bundle"
out=build/linux
rm -rf "$out"
mkdir -p "$out"
cp "$(ls -t "$bundle"/appimage/*.AppImage | head -1)" "$out/$appimage_name"
cp "$(ls -t "$bundle"/deb/*.deb | head -1)" "$out/$deb_name"
chmod +x "$out/$appimage_name"

echo "== Built"
du -sh "$out"/*
