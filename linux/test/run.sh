#!/bin/bash
# Usage: run.sh EXTENSION_DIR OUT_DIR   (inside the image built from ./Dockerfile)
#
# Starts GNOME Shell headless in Ubuntu session mode, loads the extension and
# runs check.py. Writes shot.png, shell.log, pactl.txt and result.txt to OUT_DIR.
# Exit 0 only if every check passes. The extension must expose `actor` and
# `scrollCount` on its state object while enabled.
#
# CHECK=script replaces check.py, with the same arguments.
# RUNG=1|2|3 forces a setup; without it they are tried in order:
#   1 session bus only, 2 plus a private system bus, 3 plus a mocked logind.
set -u
[ $# -eq 2 ] || { echo "usage: $0 EXTENSION_DIR OUT_DIR" >&2; exit 2; }
HERE=$(dirname "$(readlink -f "$0")")

# Outer part: one throwaway HOME and session bus per rung.
if [ -z "${LIQUID_RUNG:-}" ]; then
    EXT=$(readlink -f "$1")
    mkdir -p "$2"
    OUT=$(readlink -f "$2")
    for rung in ${RUNG:-1 2 3}; do
        tmp=$(mktemp -d)
        mkdir -m 700 "$tmp/home" "$tmp/run"
        HOME="$tmp/home" XDG_RUNTIME_DIR="$tmp/run" LIQUID_RUNG=$rung \
            dbus-run-session -- "$HERE/run.sh" "$EXT" "$OUT"
        status=$?
        cp "$OUT/shell.log" "$OUT/shell.rung$rung.log" 2>/dev/null
        # 3 means the shell never answered: the only case for the next rung.
        [ $status -ne 3 ] && exit $status
        echo "rung $rung: GNOME Shell did not come up" >&2
    done
    exit 3
fi

# Inner part: runs on the private session bus.
EXT=$1
OUT=$2
UUID=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["uuid"])' "$EXT/metadata.json") || exit 2
rm -f "$OUT/shot.png" "$OUT/shell.log" "$OUT/result.txt" "$OUT/pactl.txt"
mkdir -p "$HOME/.local/share/gnome-shell/extensions"
cp -r "$EXT" "$HOME/.local/share/gnome-shell/extensions/$UUID"

export XDG_CURRENT_DESKTOP=ubuntu:GNOME XDG_SESSION_TYPE=wayland
export GNOME_SHELL_SESSION_MODE=ubuntu LIBGL_ALWAYS_SOFTWARE=1

pids=()
trap 'kill "${pids[@]}" 2>/dev/null; pulseaudio --kill 2>/dev/null; wait 2>/dev/null' EXIT

if [ "$LIQUID_RUNG" -ge 2 ]; then
    addr=$(dbus-daemon --session --fork --print-address=1 --print-pid=1)
    export DBUS_SYSTEM_BUS_ADDRESS=$(echo "$addr" | sed -n 1p)
    pids+=("$(echo "$addr" | sed -n 2p)")
fi
if [ "$LIQUID_RUNG" -ge 3 ]; then
    python3 -m dbusmock --system --template logind >"$OUT/logind.log" 2>&1 &
    pids+=($!)
    gdbus wait --system --timeout 10 org.freedesktop.login1
fi

pulseaudio --start --exit-idle-time=-1
pactl load-module module-null-sink sink_name=test >/dev/null
pactl info >"$OUT/pactl.txt" 2>&1

gsettings set org.gnome.shell enabled-extensions "['$UUID']"
gsettings set org.gnome.shell disable-user-extensions false
gsettings set org.gnome.shell welcome-dialog-last-shown-version '999'

gnome-shell --headless --virtual-monitor 1280x800 --unsafe-mode --mode=ubuntu \
    >"$OUT/shell.log" 2>&1 &
shell=$!
pids+=($shell)

python3 "${CHECK:-$HERE/check.py}" "$UUID" "$OUT" "$shell" 2>&1 | tee "$OUT/result.txt"
status=${PIPESTATUS[0]}
echo "rung: $LIQUID_RUNG" | tee -a "$OUT/result.txt"
exit "$status"
