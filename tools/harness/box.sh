#!/bin/bash
# The harness on the instabox cloud box `liquid-wine`. Sends only run.sh and .exe files.
#
#   box.sh setup                      once: installs Wine, Xvfb and jq in the box
#   box.sh SCENARIO [EXE] [SECS]      pushes the harness and EXE, runs the scenario (see run.sh)
#   e.g. box.sh tests target/x86_64-pc-windows-gnu/debug/deps/glassbar-1234.exe 300
#
# Not run yet: no box could be created when this was written.
# Exits with the scenario's code. The first run also creates the Wine prefix.
# Afterwards: instabox suspend liquid-wine    (before: instabox resume liquid-wine)
set -euo pipefail
BOX=${BOX:-liquid-wine}
DIR=/data/home/harness
HERE=$(dirname "$(realpath "$0")")
BIN=${CARGO_TARGET_DIR:-$HERE/target}/x86_64-pc-windows-gnu/release

# A background job, since exec stops at 600 s; `jobs logs -f` ends with the job's exit code.
job() {
    local id
    id=$(instabox exec --background --json "$BOX" -- "$1" | jq -er .jobId)
    instabox jobs logs "$BOX" "$id" -f
}

case ${1:-} in
"" | -h | --help) sed -n '2,11p' "$0"; exit 2 ;;
setup)
    job "sudo apt-get update -q && sudo DEBIAN_FRONTEND=noninteractive apt-get install -yq --no-install-recommends wine wine64 xvfb xauth jq && wine --version"
    ;;
*)
    scenario=$1 exe=${2:-} secs=${3:-180}
    [[ $scenario =~ ^[a-z]+$ && $secs =~ ^[0-9]+$ ]] || { echo "bad scenario or seconds"; exit 2; }
    for f in "$HERE/run.sh" "$BIN"/{fake-shell,test-app,probe}.exe; do instabox push -p "$BOX" "$f" "$DIR/$(basename "$f")" >/dev/null; done
    remote=
    if [ -n "$exe" ]; then
        remote=$DIR/app-$(sha256sum "$exe" | cut -c1-12).exe
        instabox push "$BOX" "$exe" "$remote" >/dev/null
    fi
    job "bash $DIR/run.sh --timeout $secs $scenario $remote"
    ;;
esac
