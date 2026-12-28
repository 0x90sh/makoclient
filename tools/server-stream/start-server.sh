#!/usr/bin/env bash
# Starts a vanilla 1.21.11 server with our data pack in a folder of its own, for server-stream.py.
# Usage: start-server.sh SERVER_JAR FOLDER   Needs MAKO_ACCEPT_EULA=1 (https://aka.ms/MinecraftEULA).
set -euo pipefail
jar="$(realpath "$1")"; here="$(cd "$(dirname "$0")" && pwd)"
[ "${MAKO_ACCEPT_EULA:-}" = 1 ] || { echo "running a server needs MAKO_ACCEPT_EULA=1" >&2; exit 1; }
mkdir -p "$2/world/datapacks"
cd "$2"
echo "eula=true" > eula.txt
cp -r "$here/pack" world/datapacks/mako
python3 "$here/maps.py" world
cat > server.properties <<P
server-ip=127.0.0.1
server-port=25565
online-mode=false
enforce-secure-profile=false
network-compression-threshold=-1
enable-rcon=true
rcon.port=25575
rcon.password=stream
level-type=minecraft\:flat
generator-settings={"biome"\:"minecraft\:plains","features"\:false,"lakes"\:false,"layers"\:[{"block"\:"minecraft\:bedrock","height"\:1},{"block"\:"minecraft\:dirt","height"\:2},{"block"\:"minecraft\:grass_block","height"\:1}],"structure_overrides"\:[]}
generate-structures=false
view-distance=5
simulation-distance=5
gamemode=creative
difficulty=normal
spawn-protection=0
allow-flight=true
max-tick-time=-1
P
nohup java -Xmx2G -jar "$jar" nogui > server.log 2>&1 &
for _ in $(seq 1 240); do
  grep -q "Done (" server.log && { echo "the server is ready"; exit 0; }
  sleep 1
done
tail -n 40 server.log >&2; exit 1
