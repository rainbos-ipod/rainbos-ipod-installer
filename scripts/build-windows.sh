#!/usr/bin/env bash
# Builds the Windows app as a release for x86_64: builds it with Tauri and leaves the .msi in build/windows/, named
# for the version. It runs in Git Bash. The .msi is unsigned. Windows Installer takes a version of numbers only, so a
# prerelease such as 0.3.0-beta.1 carries 0.3.0 inside the .msi; its file name keeps the whole version. The release
# workflow runs this; the Mac job runs the checks, and CI runs them on Windows. With TAURI_SIGNING_PRIVATE_KEY (and
# TAURI_SIGNING_PRIVATE_KEY_PASSWORD) set, it also leaves the .msi's .sig for the app's updater.
set -euo pipefail

cd "$(dirname "$0")/.."

target=x86_64-pc-windows-msvc
msi_name="$(node scripts/release.mjs names "$target")"
wix="{\"bundle\":{\"windows\":{\"wix\":{\"version\":\"$(node scripts/release.mjs msi-version)\"}}}}"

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
npx tauri build --target "$target" --bundles msi --config "$wix" ${updater[@]+"${updater[@]}"} -- --locked

bundle="src-tauri/target/$target/release/bundle"
out=build/windows
rm -rf "$out"
mkdir -p "$out"
msi="$(ls -t "$bundle"/msi/*.msi | head -1)"
cp "$msi" "$out/$msi_name"
if ((${#updater[@]})); then cp "$msi.sig" "$out/$msi_name.sig"; fi

echo "== Built"
du -sh "$out"/*
