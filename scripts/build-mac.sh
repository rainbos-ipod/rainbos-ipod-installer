#!/usr/bin/env bash
# Builds the Mac app as a release: runs the checks, builds it with Tauri for one target, and leaves the .dmg and the
# zipped .app in build/mac/, named for the version and the Macs they run on. The release workflow runs this too.
#
#   scripts/build-mac.sh [--no-checks] [target]
#
# The target is universal-apple-darwin (what the workflow builds; needs the aarch64 and x86_64 Rust targets),
# aarch64-apple-darwin or x86_64-apple-darwin. It defaults to this Mac's own. --no-checks skips the tests.
set -euo pipefail

cd "$(dirname "$0")/.."

checks=1
if [[ "${1:-}" == "--no-checks" ]]; then
  checks=0
  shift
fi
target="${1:-$(rustc -vV | sed -n 's/^host: //p')}"
names="$(node scripts/release.mjs names "$target")"
dmg_name="$(sed -n 1p <<<"$names")"
zip_name="$(sed -n 2p <<<"$names")"

if ((checks)); then
  echo "== Checks"
  npm test
  npm run typecheck
  npm run check-release
  (cd src-tauri && cargo test --workspace --locked)
fi

echo "== Building for $target"
npx tauri build --target "$target" --bundles app,dmg -- --locked

bundle="src-tauri/target/$target/release/bundle"
app="$bundle/macos/Rainbow iPod Installer.app"
dmg="$(ls -t "$bundle"/dmg/*.dmg | head -1)"

out=build/mac
rm -rf "$out"
mkdir -p "$out"
cp "$dmg" "$out/$dmg_name"
ditto -c -k --sequesterRsrc --keepParent "$app" "$out/$zip_name"

echo "== Built"
du -sh "$app" "$out/$dmg_name" "$out/$zip_name"
