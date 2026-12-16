#!/usr/bin/env bash
# Puts a user-local mingw-w64 (x86_64, win32 threads) on PATH without root.
# Prints the bin directory to add to PATH. Debian/Ubuntu only.
set -euo pipefail

PKGS=(
  gcc-mingw-w64-x86-64-win32 gcc-mingw-w64-x86-64-win32-runtime gcc-mingw-w64-base
  binutils-mingw-w64-x86-64 mingw-w64-x86-64-dev mingw-w64-common
)

if command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1; then
  dirname "$(command -v x86_64-w64-mingw32-gcc)"
  exit 0
fi

ROOT="${MINGW_CACHE:-$HOME/.cache/mako/mingw-w64}"
BIN="$ROOT/root/usr/bin"
if [ -x "$BIN/x86_64-w64-mingw32-gcc" ]; then
  echo "$BIN"
  exit 0
fi

command -v apt-get >/dev/null 2>&1 || { echo "mingw-w64.sh: needs apt-get" >&2; exit 1; }

TMP="$ROOT.tmp"
rm -rf "$TMP"
mkdir -p "$TMP/lists/partial" "$TMP/cache/archives/partial" "$TMP/debs" "$TMP/root" "$TMP/sources"
# The runner image's Microsoft repository has answered 403, which fails the whole update; nothing here comes from it.
for f in /etc/apt/sources.list.d/*; do
  [ -e "$f" ] || continue
  case "$(basename "$f")" in microsoft-prod.*) ;; *) cp "$f" "$TMP/sources/" ;; esac
done
APT=(
  apt-get -q
  -o "Dir::State::Lists=$TMP/lists"
  -o "Dir::Cache=$TMP/cache"
  -o "Debug::NoLocking=1"
  -o "Dir::Etc::sourceparts=$TMP/sources"
  # A slow mirror once held CI for 38 minutes; give up on a stalled connection and retry instead.
  -o "Acquire::Retries=3"
  -o "Acquire::http::Timeout=30"
  -o "Acquire::https::Timeout=30"
)
"${APT[@]}" update >&2
(cd "$TMP/debs" && "${APT[@]}" download "${PKGS[@]}" >&2)
for deb in "$TMP"/debs/*.deb; do
  dpkg -x "$deb" "$TMP/root"
done
for tool in "$TMP"/root/usr/bin/x86_64-w64-mingw32-*-win32; do
  name="$(basename "$tool")"
  ln -sf "$name" "$TMP/root/usr/bin/${name%-win32}"
done
rm -rf "$TMP/lists" "$TMP/cache" "$TMP/debs"
"$TMP/root/usr/bin/x86_64-w64-mingw32-gcc" --version >/dev/null
rm -rf "$ROOT"
mv "$TMP" "$ROOT"
echo "$BIN"
