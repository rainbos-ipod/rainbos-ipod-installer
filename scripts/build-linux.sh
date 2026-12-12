#!/usr/bin/env bash
# Builds the Linux app as a release for x86_64: builds it with Tauri and leaves the AppImage and the .deb in
# build/linux/, named for the version. It needs Tauri's system libraries (see the release workflow). The release
# workflow runs this; the Mac job runs the checks, and CI runs them on Linux. With TAURI_SIGNING_PRIVATE_KEY (and
# TAURI_SIGNING_PRIVATE_KEY_PASSWORD) set, it also leaves the AppImage's .sig for the app's updater.
set -euo pipefail

cd "$(dirname "$0")/.."

target=x86_64-unknown-linux-gnu
names="$(node scripts/release.mjs names "$target")"
appimage_name="$(sed -n 1p <<<"$names")"
deb_name="$(sed -n 2p <<<"$names")"

# The update files, signed for the app's updater, are made only when the updater's private key is set, as it is in
# the release workflow; without it, as in a fork or on a developer's computer, the build makes none.
updater=()
if [[ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ]]; then
  node scripts/release.mjs check-updater-key
  updater=(--config '{"bundle":{"createUpdaterArtifacts":true}}')
else
  unset TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD
fi

echo "== Building for $target"
npx tauri build --target "$target" --bundles appimage,deb ${updater[@]+"${updater[@]}"} -- --locked

bundle="src-tauri/target/$target/release/bundle"
out=build/linux
rm -rf "$out"
mkdir -p "$out"
appimage="$(ls -t "$bundle"/appimage/*.AppImage | head -1)"
cp "$appimage" "$out/$appimage_name"
if ((${#updater[@]})); then cp "$appimage.sig" "$out/$appimage_name.sig"; fi
cp "$(ls -t "$bundle"/deb/*.deb | head -1)" "$out/$deb_name"
chmod +x "$out/$appimage_name"

echo "== Built"
du -sh "$out"/*
