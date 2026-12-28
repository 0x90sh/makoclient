#!/bin/bash
# Build "Mako Client.app" (the Slint launcher and the client in Contents/MacOS) and a .dmg of it, on macOS.
# Needs the Xcode command line tools, python3 and Rust with both Apple targets:
#   rustup target add aarch64-apple-darwin x86_64-apple-darwin
# Usage: tools/package-launcher-macos.sh [--arch universal|arm64|x86_64]   (default: universal)
# Output: .local/release/<version>/MakoClient-<version>-macos-<arch>.dmg and SHA256SUMS-macos.
# Signing is ad-hoc unless MACOS_SIGN_IDENTITY names a "Developer ID Application" identity in a keychain.
# With that identity and MACOS_NOTARY_APPLE_ID, MACOS_NOTARY_TEAM_ID and MACOS_NOTARY_PASSWORD (an app-specific
# password) the app and the .dmg are also notarised and stapled.
# A universal build with MAKO_UPDATE_PUBKEY and MAKO_UPDATE_ENDPOINT set (both compiled into the launcher) also
# writes MakoClient-<version>-macos-universal.app.tar.gz, the self-update payload. release-macos.yml signs it.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
arch=universal
while [ $# -gt 0 ]; do
  case "$1" in
    --arch) arch="${2:?--arch needs universal, arm64 or x86_64}"; shift 2 ;;
    *) echo "Unknown argument: $1" >&2; exit 2 ;;
  esac
done
case "$arch" in
  universal) targets="aarch64-apple-darwin x86_64-apple-darwin" ;;
  arm64) targets="aarch64-apple-darwin" ;;
  x86_64) targets="x86_64-apple-darwin" ;;
  *) echo "Unknown architecture: $arch" >&2; exit 2 ;;
esac
[ "$(uname -s)" = Darwin ] || { echo "This script runs on macOS only." >&2; exit 1; }

identity="${MACOS_SIGN_IDENTITY:--}"
notarise=0
if [ "$identity" != - ] && [ -n "${MACOS_NOTARY_APPLE_ID:-}" ] && [ -n "${MACOS_NOTARY_TEAM_ID:-}" ] &&
  [ -n "${MACOS_NOTARY_PASSWORD:-}" ]; then
  notarise=1
fi

cd "$root"
export MACOSX_DEPLOYMENT_TARGET=11.0
version="$(python3 -c 'import json; print(json.load(open("crates/mako-launcher/tauri.conf.json"))["version"])')"
target_dir="$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')"
out="$root/.local/release/$version"
work="$root/.local/release-work/macos"
app="$work/dmg/Mako Client.app"
rm -rf "$work"
mkdir -p "$out" "$app/Contents/MacOS" "$app/Contents/Resources"

# Each slice uses the target's default CPU (apple-m1, penryn), and nothing strips the binaries: crash backtraces
# need the symbol names (docs/build-speed.md).
for target in $targets; do
  cargo build --release --target "$target" -p mako-client -p mako-launcher-slint
done

# install_binary BUILT_NAME NAME_IN_APP
install_binary() {
  local built="$1" name="$2" inputs=()
  for target in $targets; do
    inputs+=("$target_dir/$target/release/$built")
  done
  if [ "${#inputs[@]}" -gt 1 ]; then
    lipo -create "${inputs[@]}" -output "$app/Contents/MacOS/$name"
  else
    cp "${inputs[0]}" "$app/Contents/MacOS/$name"
  fi
  chmod 755 "$app/Contents/MacOS/$name"
}
install_binary mako-launcher-slint mako-launcher
install_binary mako-client mako-client

sed "s/@VERSION@/${version%%-*}/g" tools/macos/Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist" tools/macos/entitlements.plist
cp LICENSE THIRD_PARTY_NOTICES.md "$app/Contents/Resources/"

iconset="$work/AppIcon.iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" web/assets/mako-logo-512.png --out "$iconset/icon_${size}x${size}.png" >/dev/null
  # The art is 512 px, so there is no 1024 px (512@2x) image.
  if [ "$size" -lt 512 ]; then
    double=$((size * 2))
    sips -z "$double" "$double" web/assets/mako-logo-512.png --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
  fi
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/AppIcon.icns"

sign() {
  if [ "$identity" = - ]; then
    codesign --force --sign - "$1"
  else
    codesign --force --sign "$identity" --timestamp --options runtime \
      --entitlements tools/macos/entitlements.plist "$1"
  fi
}
# Inside out: the client first, then the bundle, which signs the launcher and seals everything.
sign "$app/Contents/MacOS/mako-client"
sign "$app"
codesign --verify --deep --strict "$app"

# notarise FILE: upload and wait. notarytool exits with 0 for a rejected upload too, so read the status.
notarise_file() {
  local result
  result="$(xcrun notarytool submit "$1" --apple-id "$MACOS_NOTARY_APPLE_ID" --team-id "$MACOS_NOTARY_TEAM_ID" \
    --password "$MACOS_NOTARY_PASSWORD" --wait --timeout 45m)"
  printf '%s\n' "$result"
  printf '%s\n' "$result" | grep -q 'status: Accepted' || { echo "Notarisation of $1 failed." >&2; exit 1; }
}

# The app gets its own ticket, so a copy taken out of the .dmg also starts without a network.
if [ "$notarise" = 1 ]; then
  ditto -c -k --keepParent "$app" "$work/notarise.zip"
  notarise_file "$work/notarise.zip"
  xcrun stapler staple "$app"
fi

# The self-update payload, taken after stapling. The launcher accepts only plain files and folders, so no ditto or
# tar: they add links and "._" files.
payload=""
if [ "$arch" = universal ] && [ -n "${MAKO_UPDATE_PUBKEY:-}" ] && [ -n "${MAKO_UPDATE_ENDPOINT:-}" ]; then
  payload="MakoClient-$version-macos-universal.app.tar.gz"
  rm -f "$out/$payload" "$out/$payload.sig"
  python3 - "$app" "$out/$payload" <<'PY'
import os, sys, tarfile

def plain(info):
    if not (info.isfile() or info.isdir()):
        raise SystemExit(f'{info.name} is not a plain file or folder.')
    info.uid = info.gid = 0
    info.uname = info.gname = ''
    return info

with tarfile.open(sys.argv[2], 'w:gz', format=tarfile.USTAR_FORMAT) as archive:
    archive.add(sys.argv[1], arcname=os.path.basename(sys.argv[1]), filter=plain)
PY
else
  echo "No self-update payload: it needs a universal build with MAKO_UPDATE_PUBKEY and MAKO_UPDATE_ENDPOINT."
fi

ln -s /Applications "$work/dmg/Applications"
name="MakoClient-$version-macos-$arch.dmg"
rm -f "$out/$name"
# hdiutil sometimes reports "Resource busy" on hosted runners.
for attempt in 1 2 3; do
  if hdiutil create -volname "Mako Client" -srcfolder "$work/dmg" -fs HFS+ -format UDZO -ov "$out/$name"; then
    break
  fi
  [ "$attempt" != 3 ] || { echo "hdiutil could not create $name." >&2; exit 1; }
  sleep 10
done
if [ "$identity" != - ]; then
  codesign --force --sign "$identity" --timestamp "$out/$name"
fi
if [ "$notarise" = 1 ]; then
  notarise_file "$out/$name"
  xcrun stapler staple "$out/$name"
fi
(cd "$out" && shasum -a 256 "$name" ${payload:+"$payload"} > SHA256SUMS-macos)

echo "Disk image: $out/$name"
if [ "$identity" = - ]; then
  echo "Signed ad-hoc only: macOS blocks a copy downloaded with a browser until the player allows it."
elif [ "$notarise" = 0 ]; then
  echo "Signed with Developer ID but not notarised: the MACOS_NOTARY_* variables are not all set."
fi
