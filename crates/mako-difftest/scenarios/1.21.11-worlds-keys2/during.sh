# Runs beside the recorder. After the first backup nothing can be written to the folder for backups, so the
# next one fails (a file in its place ends the game). The last scene creates a world, which the recorder cannot follow: this lists the
# worlds and ends the run.
out=$1
run=tools/oracle-1211/run
until [ -f "$out/d1_backup.json" ]; do sleep 0.2; done
ls "$run/backups"
chmod 555 "$run/backups"
until [ -f "$out/screenshots/z_create-01_seed.png" ]; do sleep 1; done
sleep 30
python3 -I - "$run/saves" <<'PY'
import gzip, pathlib, struct, sys
for file in sorted(pathlib.Path(sys.argv[1]).glob("*/level.dat")):
    data = gzip.decompress(file.read_bytes())
    at = data.find(b"\x08\x00\x09LevelName") + 12
    size = struct.unpack(">H", data[at:at + 2])[0]
    name = data[at + 2:at + 2 + size].decode()
    at = data.find(b"\x04\x00\x04seed") + 7
    print(repr(file.parent.name), repr(name), struct.unpack(">q", data[at:at + 8])[0])
PY
pkill -f mako.oracle
