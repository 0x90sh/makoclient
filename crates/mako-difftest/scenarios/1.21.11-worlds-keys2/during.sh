# Runs beside the recorder. After the first backup nothing can be written to the folder for backups, so the
# next one fails (a file in its place ends the game).
out=$1
run=tools/oracle-1211/run
until [ -f "$out/d1_backup.json" ]; do sleep 0.2; done
ls "$run/backups"
chmod 555 "$run/backups"
