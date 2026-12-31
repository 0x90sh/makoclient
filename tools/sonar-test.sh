#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
dir="$root/.local/sonar-server"
runs=3
versions=(1.21.11 1.8.9)
port=25577
while [[ $# -gt 0 ]]; do
  case "$1" in
    --runs) runs="$2"; shift 2 ;;
    --mc-version) versions=("$2"); shift 2 ;;
    --port) port="$2"; shift 2 ;;
    *) echo "usage: sonar-test.sh [--runs N] [--mc-version 1.21.11|1.8.9] [--port N]" >&2; exit 2 ;;
  esac
done

fetch() {
  local file="$1" url="$2" sha="$3"
  [[ -f "$file" ]] && echo "$sha  $file" | sha256sum -c --status && return
  curl -fsSL "$url" -o "$file"
  echo "$sha  $file" | sha256sum -c --status || { echo "wrong checksum: $file" >&2; exit 1; }
}

mkdir -p "$dir/plugins/bStats" "$dir/logs"
velocity=b42e65870c967e066c4ec464fcebfa115658facb676e0cce6077116b094e0b78
fetch "$dir/velocity.jar" \
  "https://fill-data.papermc.io/v1/objects/$velocity/velocity-4.4.1-1.jar" "$velocity"
fetch "$dir/plugins/Sonar-Velocity.jar" \
  "https://github.com/jonesdevelopment/sonar/releases/download/2.1.55/Sonar-Velocity.jar" \
  65b6e082d3fbd0af894ca7883be0d2da3ca9e4e06d3ec90d768a2f30f99693ec

printf 'enabled=false\n' > "$dir/plugins/bStats/config.txt"
cat > "$dir/velocity.toml" <<EOF
config-version = "2.7"
bind = "127.0.0.1:$port"
online-mode = false
force-key-authentication = false
player-info-forwarding-mode = "NONE"

[servers]
try = []

[forced-hosts]

[advanced]
login-ratelimit = 0
EOF

proxy_pid=""
stop_proxy() {
  [[ -n "$proxy_pid" ]] || return 0
  kill "$proxy_pid" 2>/dev/null || true
  wait "$proxy_pid" 2>/dev/null || true
  proxy_pid=""
}
trap stop_proxy EXIT

start_proxy() {
  cd "$dir"
  java -Xmx512M -jar velocity.jar > console.log 2>&1 &
  proxy_pid=$!
  cd "$root"
  for ((i = 0; i < 180; i++)); do
    grep -aq "Listening on" "$dir/console.log" && return
    kill -0 "$proxy_pid" 2>/dev/null || break
    sleep 1
  done
  tail -n 30 "$dir/console.log" >&2
  echo "the proxy did not start" >&2
  exit 1
}

config="$dir/plugins/sonar/config.yml"
if [[ ! -f "$config" ]]; then
  start_proxy
  stop_proxy
fi
sed -i.bak -e 's/check-for-updates: true/check-for-updates: false/' \
  -e 's/blacklist-threshold: [0-9]*/blacklist-threshold: 0/' "$config"
start_proxy

if [[ -n "${MAKO_CLIENT_BIN:-}" ]]; then
  exe="$MAKO_CLIENT_BIN"
else
  cargo build -q -p mako-client
  exe="${CARGO_TARGET_DIR:-$root/target}/debug/mako-client"
fi

idle="$dir/idle.route"
echo 200 > "$idle"
failed=0
for version in "${versions[@]}"; do
  for ((run = 1; run <= runs; run++)); do
    name="Sonar${version//./}_${run}_$((RANDOM % 1000))"
    if [[ "$version" == 1.8.9 ]]; then
      args=(--bot idle --seconds 15)
    else
      args=(--game-version "$version" --bot-route "$idle")
    fi
    "$exe" --connect "127.0.0.1:$port" --name "$name" --headless "${args[@]}" \
      > "$dir/logs/$name.log" 2>&1 || true
    if grep -aq "$name has been verified successfully" "$dir/console.log"; then
      echo "$version run $run: passed"
    else
      echo "$version run $run: FAILED (see $dir/logs/$name.log and $dir/console.log)"
      failed=1
    fi
    sleep 6
  done
done
exit "$failed"
