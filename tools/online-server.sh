#!/usr/bin/env bash
# Joins the real 1.21.11 server in online mode with our client, without an account: the server is told to ask
# tools/account-fixture.py on this machine in place of Mojang's services. It wants signed chat
# (enforce-secure-profile). Runs the ignored tests of crates/mako-client-v774/tests/online_server.rs.
#
#   MAKO_ACCEPT_EULA=1 tools/online-server.sh
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
port=25571
accounts=25590
dir="$root/.local/test-server/1.21.11"
mkdir -p "$dir"
rm -f "$dir/requests.json" "$dir/console.log"
# Only for the first start: tools/test-server.sh leaves an existing file alone.
cat > "$dir/server.properties" <<EOF
server-port=$port
server-ip=127.0.0.1
online-mode=true
enforce-secure-profile=true
spawn-protection=0
level-type=minecraft\\:flat
generate-structures=false
view-distance=3
spawn-monsters=false
max-players=8
use-native-transport=false
EOF

pids=()
stop() {
  for pid in "${pids[@]}"; do kill "$pid" 2>/dev/null || true; done
  wait 2>/dev/null || true
}
trap stop EXIT

python3 -I "$root/tools/account-fixture.py" --port "$accounts" --log "$dir/requests.json" \
  --player "fixture-alice:Alice:0f1c5e0a4b7d4c0e8a3a5d2f6b9e1c01" \
  --player "fixture-bob:Bob:0f1c5e0a4b7d4c0e8a3a5d2f6b9e1c02" \
  --player "fixture-carol:Carol:0f1c5e0a4b7d4c0e8a3a5d2f6b9e1c03" &
pids+=($!)

hosts="-Dminecraft.api.env=custom"
for host in auth account profiles session services; do
  hosts+=" -Dminecraft.api.$host.host=http://127.0.0.1:$accounts"
done
JAVA_TOOL_OPTIONS="$hosts" "$root/tools/test-server.sh" 1.21.11 "$port" > "$dir/console.log" 2>&1 &
pids+=($!)

for _ in $(seq 1 180); do
  grep -q "Done (" "$dir/console.log" 2>/dev/null && break
  kill -0 "${pids[1]}" 2>/dev/null || break
  sleep 1
done
grep -q "Done (" "$dir/console.log" || { cat "$dir/console.log"; echo "the server did not start" >&2; exit 1; }

code=0
MAKO_ONLINE_SERVER="127.0.0.1:$port" MAKO_ACCOUNTS="http://127.0.0.1:$accounts" MAKO_SERVER_LOG="$dir/console.log" \
  cargo test -p mako-client-v774 --test online_server -- --ignored --nocapture --test-threads=1 || code=$?
echo "--- the server's own words"
cat "$dir/console.log"
exit "$code"
