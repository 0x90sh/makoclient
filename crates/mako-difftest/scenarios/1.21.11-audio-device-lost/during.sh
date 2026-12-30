# Takes the second sound device away while the client plays to it, brings it back later, and
# writes down which device the client plays to.
out="$1"
second() { pactl load-module module-null-sink sink_name=second sink_properties=device.description=SecondSink; }
reached() { grep -qa "scenario $1" "$out/oracle.log" 2>/dev/null; }
state=kept
while true; do
  if [ "$state" = kept ] && reached device_lost; then
    sleep 4; pactl unload-module "$(pactl list short modules | grep sink_name=second | cut -f1)"; state=lost
    echo "$(date +%s%3N) the second device is gone"
  elif [ "$state" = lost ] && reached device_back; then
    sleep 4; second; state=back
    echo "$(date +%s%3N) the second device is back"
  fi
  echo "$(date +%s%3N) $(pactl list short sinks | cut -f1,2 | tr '\t\n' ':;') plays to $(pactl list short sink-inputs | cut -f2 | tr '\n' ' ')"
  sleep 0.2
done
