#!/usr/bin/env bash
# Builds the Windows app as a release for x86_64: builds it with Tauri and leaves the .msi in build/windows/, named
# for the version. It runs in Git Bash. The .msi is unsigned. Windows Installer takes a version of numbers only, so a
# prerelease such as 0.3.0-beta.1 carries 0.3.0 inside the .msi; its file name keeps the whole version. The release
# workflow runs this; the Mac job runs the checks, and CI runs them on Windows.
set -euo pipefail

cd "$(dirname "$0")/.."

target=x86_64-pc-windows-msvc
msi_name="$(node scripts/release.mjs names "$target")"
wix="{\"bundle\":{\"windows\":{\"wix\":{\"version\":\"$(node scripts/release.mjs msi-version)\"}}}}"

echo "== Building for $target"
npx tauri build --target "$target" --bundles msi --config "$wix" -- --locked

bundle="src-tauri/target/$target/release/bundle"
out=build/windows
rm -rf "$out"
mkdir -p "$out"
cp "$(ls -t "$bundle"/msi/*.msi | head -1)" "$out/$msi_name"

echo "== Built"
du -sh "$out"/*
