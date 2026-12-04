#!/bin/bash
# Runs inside the virtual X server (called by run-desk.sh). Starts the two sources and the window, drives it with xdotool, listens on
# the private null sink and writes a report.
set -uo pipefail
out=$1 bin=$2 ex=$3
[ -z "${WAYLAND_DISPLAY:-}" ] || { echo "refusing: WAYLAND_DISPLAY is set" >&2; exit 3; }
case "${DISPLAY:-}" in :0|:1|"") echo "refusing: DISPLAY=${DISPLAY:-unset} is not a virtual server" >&2; exit 3;; esac
log=$out/app.log report=$out/report.txt
: >"$log"; : >"$report"
fail=0
say() { echo "## $*" | tee -a "$report"; }
check() { local d=$1; shift; if "$@"; then say "PASS $d"; else say "FAIL $d"; fail=1; fi; }
expect_msg() { for _ in $(seq 50); do grep -q "^message: $1" "$log" && return 0; sleep 0.2; done; return 1; }
t=$out/run; mkdir -p "$t"; : >"$t/allow"
"$ex/route_link" send --link "$t/dm-link" --allow "$t/allow" --seconds 300 >"$out/dm.log" 2>&1 & dm=$!
for _ in $(seq 50); do [ -s "$t/dm-link" ] && break; sleep 0.2; done
"$ex/click_source" --follow "$t/dm-link" --register "$t/allow" --link "$t/click-link" --hold 25 --seconds 300 >"$out/click.log" 2>&1 & cl=$!
for _ in $(seq 100); do [ -s "$t/click-link" ] && break; sleep 0.2; done
openbox --config-file "$(dirname "$0")/openbox-rc.xml" >"$out/wm.log" 2>&1 & wm=$!
sleep 1
CONTROLLER_AUDIO=pipewire CONTROLLER_LOG=1 CONTROLLER_EXIT_AFTER_MS=120000 "$bin" --live dm="$t/dm-link:dm/out" --live click="$t/click-link:click/out" \
  --register "$t/allow" --align 80 --out "$out/takes" >>"$log" 2>&1 &
pid=$!
sleep 0.3
envs=$(tr '\0' '\n' </proc/$pid/environ | grep -E '^(DISPLAY|WAYLAND_DISPLAY|XDG_RUNTIME_DIR|PIPEWIRE_RUNTIME_DIR)=' | sed 's/^/   /')
trap 'kill $pid $wm $dm $cl 2>/dev/null' EXIT
for _ in $(seq 100); do grep -q "window opened" "$log" && break; sleep 0.2; done
grep -q "window opened" "$log" || { say "window did not open"; cat "$log"; exit 1; }
say "status: $(grep '^controller ' "$log" | sed 's/^controller [^ ]* · //')"
# read at the start: later the process's environment block can be overwritten, and the read comes back empty
say "environment of the window (read at start):"
echo "$envs" | tee -a "$report"
win=$(xdotool search --pid $pid 2>/dev/null | tail -1)
xdotool windowfocus "$win" 2>/dev/null; sleep 0.3
eval "$(xdotool getwindowgeometry --shell "$win")"
say "window ${WIDTH}x${HEIGHT}"
shot() { import -window root "$out/$1.png" 2>/dev/null && echo "## screenshot $1.png (virtual display)" >>"$report"; }
peak() { # peak SECONDS COMMAND...: the null sink's peak (0 to 32768) while COMMAND runs and SECONDS after
  local secs=$1; shift
  rm -f "$out/cap.raw"
  pw-record --target dm-null-sink -P stream.capture.sink=true --rate 48000 --channels 2 --format s16 "$out/cap.raw" 2>>"$out/capture.log" &
  local rec=$!
  sleep 0.6; "$@"; sleep "$secs"
  kill $rec 2>/dev/null; wait $rec 2>/dev/null
  od -An -v -t d2 -w2 "$out/cap.raw" | awk 'BEGIN{m=0} {v=$1<0?-$1:$1; if(v>m)m=v} END{print m}'
}
nothing() { :; }
louder() { [ "$1" -gt "$2" ]; }
quieter() { [ "$1" -lt "$2" ]; }
click() { xdotool mousemove --window "$win" "$1" "$2"; sleep 0.2; xdotool click 1; sleep 0.4; }
sleep 4
shot 01-live
# button positions in the client area, from 01-live.png (DESK_COORDS overrides: a file of shell assignments)
REC_X=40 REC_Y=48 EXPORT_X=128 EXPORT_Y=48 FORMAT_X=190 FORMAT_Y=48 FLAC_X=190 FLAC_Y=105
MUTE_DM_X=612 MUTE_DM_Y=425 X_FIRST_X=446 X_FIRST_Y=273 UNDO_X=269 UNDO_Y=50
GAIN_DM_X=627 GAIN_DM_Y=309 FADER_DM_LOW_X=592 FADER_DM_Y=332
[ -n "${DESK_COORDS:-}" ] && . "$DESK_COORDS"

say "== sound =="
p=$(peak 2 nothing); say "both sources through the master: peak $p"; check "the mix sounds" louder "$p" 1000
if [ "$MUTE_DM_X" -gt 0 ]; then
  click "$MUTE_DM_X" "$MUTE_DM_Y"; shot 02-dm-muted
  q=$(peak 2 nothing); say "dm strip muted: peak $q"; check "muting the drum machine lowers the mix" quieter "$q" "$p"
  click "$MUTE_DM_X" "$MUTE_DM_Y"
fi

say "== typed gain, fader slider, format list =="
if [ "$GAIN_DM_X" -gt 0 ]; then
  click "$GAIN_DM_X" "$GAIN_DM_Y"
  for k in BackSpace minus 1 2 Return; do xdotool key --window "$win" "$k"; sleep 0.15; done
  check "typing -12 sets the dm gain" expect_msg "dm -12 dB"
  click "$GAIN_DM_X" "$GAIN_DM_Y"
  for k in BackSpace BackSpace BackSpace BackSpace 2 0 Return; do xdotool key --window "$win" "$k"; sleep 0.15; done
  check "typing 20 is held to the top" expect_msg "dm limited to 6 dB"
  click "$FADER_DM_LOW_X" "$FADER_DM_Y"; shot 02b-fader-low
  q=$(peak 2 nothing); say "dm fader near the bottom: peak $q"; check "the fader slider lowers the mix" quieter "$q" "$p"
  click "$GAIN_DM_X" "$GAIN_DM_Y"
  for k in BackSpace BackSpace BackSpace BackSpace 0 Return; do xdotool key --window "$win" "$k"; sleep 0.15; done
  check "typing 0 puts it back" expect_msg "dm 0 dB"
  click "$FORMAT_X" "$FORMAT_Y"; shot 02c-formats
  click "$FLAC_X" "$FLAC_Y"; check "the format list picks FLAC" expect_msg "Exports are FLAC files"
  click "$FORMAT_X" "$FORMAT_Y"; click "$FORMAT_X" "$(( FLAC_Y - 26 ))"; check "and back to WAV" expect_msg "Exports are WAV files"
fi

say "== record and export =="
click $REC_X $REC_Y; check "Record starts" expect_msg "Recording"
sleep 5; shot 03-recording
click $REC_X $REC_Y; check "Stop keeps the take" expect_msg "Recorded"
click $EXPORT_X $EXPORT_Y; check "Export writes the take" expect_msg "Wrote 3 files"
for f in mix.wav stems/dm.wav stems/click.wav; do check "take-1/$f exists" test -s "$out/takes/take-1/$f"; done
say "files: $(cd "$out/takes" && find . -type f -printf '%p %s bytes; ')"
if [ "$X_FIRST_X" -gt 0 ]; then
  say "== disconnect and undo =="
  click "$X_FIRST_X" "$X_FIRST_Y"; check "× disconnects" expect_msg "Disconnected"; shot 04-disconnected
  click "$UNDO_X" "$UNDO_Y"; check "Undo restores it" expect_msg "Undone"
fi
sleep 2; shot 05-end
say "link lines at the end: $(grep -c . "$log") log lines"
[ $fail -eq 0 ] && say "ALL PASS" || say "SOME FAILED"
exit $fail
