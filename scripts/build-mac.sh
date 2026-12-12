#!/usr/bin/env bash
# Builds the Mac app as a release: runs the checks, builds it with Tauri for one target, and leaves the .dmg and the
# zipped .app in build/mac/, named for the version and the Macs they run on. The release workflow runs this too.
#
#   scripts/build-mac.sh [--no-checks] [target]
#
# The target is universal-apple-darwin (what the workflow builds; needs the aarch64 and x86_64 Rust targets),
# aarch64-apple-darwin or x86_64-apple-darwin. It defaults to this Mac's own. --no-checks skips the tests.
#
# Without signing settings the app is ad-hoc signed, as tauri.conf.json's signingIdentity "-" says. With
# APPLE_SIGNING_IDENTITY naming a Developer ID Application identity, Tauri signs the app with it and the hardened
# runtime, from the keychain or from APPLE_CERTIFICATE and APPLE_CERTIFICATE_PASSWORD. With APPLE_API_ISSUER,
# APPLE_API_KEY and APPLE_API_KEY_PATH as well, Tauri notarises the app and staples the ticket to it, and this
# script then notarises the .dmg and staples it too.
#
# With TAURI_SIGNING_PRIVATE_KEY (and TAURI_SIGNING_PRIVATE_KEY_PASSWORD) set, it also leaves the update file, the
# .app.tar.gz, and its .sig for the app's updater.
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
updater_name="$(sed -n 3p <<<"$names")"

# Tauri takes a variable that is set but empty as a value, so an empty one would replace the ad-hoc identity.
[[ -n "${APPLE_CERTIFICATE:-}" ]] || unset APPLE_CERTIFICATE
[[ -n "${APPLE_CERTIFICATE_PASSWORD:-}" ]] || unset APPLE_CERTIFICATE_PASSWORD
[[ -n "${APPLE_SIGNING_IDENTITY:-}" ]] || unset APPLE_SIGNING_IDENTITY
[[ -n "${APPLE_API_ISSUER:-}" ]] || unset APPLE_API_ISSUER
[[ -n "${APPLE_API_KEY:-}" ]] || unset APPLE_API_KEY
[[ -n "${APPLE_API_KEY_PATH:-}" ]] || unset APPLE_API_KEY_PATH
signed=0
if [[ -n "${APPLE_SIGNING_IDENTITY:-}" && "$APPLE_SIGNING_IDENTITY" != "-" ]]; then signed=1; fi
notarise=0
if ((signed)) && [[ -n "${APPLE_API_ISSUER:-}" && -n "${APPLE_API_KEY:-}" && -n "${APPLE_API_KEY_PATH:-}" ]]; then notarise=1; fi

# The update files, signed for the app's updater, are made only when the updater's private key is set, as it is in
# the release workflow; without it, as in a fork or on a developer's computer, the build makes none.
updater=()
if [[ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ]]; then
  node scripts/release.mjs check-updater-key
  updater=(--config '{"bundle":{"createUpdaterArtifacts":true}}')
else
  unset TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD
fi

if ((checks)); then
  echo "== Checks"
  npm test
  npm run typecheck
  npm run check-release
  (cd src-tauri && cargo test --workspace --locked)
fi

if ((notarise)); then
  echo "== Building for $target, signed with Developer ID and notarised"
elif ((signed)); then
  echo "== Building for $target, signed with Developer ID but not notarised (no APPLE_API_* settings)"
else
  echo "== Building for $target, ad-hoc signed"
fi
npx tauri build --target "$target" --bundles app,dmg ${updater[@]+"${updater[@]}"} -- --locked

bundle="src-tauri/target/$target/release/bundle"
app="$bundle/macos/RainbOS iPod Installer.app"
dmg="$(ls -t "$bundle"/dmg/*.dmg | head -1)"

out=build/mac
rm -rf "$out"
mkdir -p "$out"
cp "$dmg" "$out/$dmg_name"
# Tauri notarises the .app and staples it before it makes the .dmg, and signs the .dmg, but leaves the .dmg itself
# unnotarised.
if ((notarise)); then
  echo "== Notarising the .dmg"
  result="$(xcrun notarytool submit "$out/$dmg_name" --key "$APPLE_API_KEY_PATH" --key-id "$APPLE_API_KEY" \
    --issuer "$APPLE_API_ISSUER" --wait --output-format json)"
  echo "$result"
  status="$(node -e 'console.log(JSON.parse(process.argv[1]).status)' "$result")"
  if [[ "$status" != "Accepted" ]]; then
    id="$(node -e 'console.log(JSON.parse(process.argv[1]).id)' "$result")"
    xcrun notarytool log "$id" --key "$APPLE_API_KEY_PATH" --key-id "$APPLE_API_KEY" --issuer "$APPLE_API_ISSUER" || true
    echo "build-mac: Apple's notary service gave the .dmg the status $status" >&2
    exit 1
  fi
  xcrun stapler staple "$out/$dmg_name"
fi
ditto -c -k --sequesterRsrc --keepParent "$app" "$out/$zip_name"
if ((${#updater[@]})); then
  cp "$app.tar.gz" "$out/$updater_name"
  cp "$app.tar.gz.sig" "$out/$updater_name.sig"
fi

echo "== Built"
du -sh "$app" "$out/$dmg_name" "$out/$zip_name"
