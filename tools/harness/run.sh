#!/bin/bash
# Runs one scenario of the liquid-taskbar harness: one Xvfb session, one Wine prefix.
#
#   run.sh [--timeout SECS] [SCENARIO [EXE]]
#     selftest     the harness alone (default)
#     try EXE      EXE next to fake-shell for 20 s: records how far it gets
#     tests EXE    EXE is a Rust test executable: runs it, one test at a time
#     app EXE      the real app's scenario (not written yet)
#
# Exit code: 0 passed, 1 a check failed, 2 usage, 75 the prefix is in use, 77 scenario not
# written yet, 124 timed out; `tests` gives the test executable's own code.
# Logs (one file per program) go to a new folder under harness-runs.
#
# Works in two places: on the build machine, and in a folder that holds this file and the
# three .exe files (what box.sh pushes). Needs wine, xvfb-run, jq, flock.
# Environment: BUILD (folder for logs and the prefix, default target/ here), WINEPREFIX (default
# $BUILD/wine-harness, set up on the first run; never ~/.wine), CARGO_TARGET_DIR, BOOT_LIMIT
# (seconds to set the prefix up). A prefix set up elsewhere needs an empty .harness-ready file.
# Build first:
#   cargo zigbuild --release --target x86_64-pc-windows-gnu
set -u
HERE=$(dirname "$(realpath "$0")")
if [ -f "$HERE/fake-shell.exe" ]; then
    BUILD=${BUILD:-$HERE}
    BIN=$HERE
else
    BUILD=${BUILD:-$HERE/target}
    BIN=${CARGO_TARGET_DIR:-$HERE/target}/x86_64-pc-windows-gnu/release
fi
export BUILD WINEPREFIX=${WINEPREFIX:-$BUILD/wine-harness}
RUNS=$BUILD/harness-runs
WINESERVER=$(command -v wineserver || ls /usr/lib/x86_64-linux-gnu/wine/wineserver /usr/lib/wine/wineserver* 2>/dev/null | head -1)
READY=$WINEPREFIX/.harness-ready
BOOT_LIMIT=${BOOT_LIMIT:-1500} # over 25 minutes on a busy NTFS disk
# No menu entries in the user's desktop, no Mono or Gecko download prompts.
export WINEDLLOVERRIDES="winemenubuilder.exe=d;mscoree=d;mshtml=d"
export LC_ALL=C.UTF-8

# ---------------------------------------------------------------- helpers for scenarios

FAILS=0
FDS=()
note() { echo "     $*"; }
pass() { echo "ok   $*"; }
fail() { echo "FAIL $*"; FAILS=$((FAILS + 1)); }
check() { local what=$1; shift; if "$@" >/dev/null; then pass "$what"; else fail "$what"; fi; }

# start NAME EXE [ARGS]: a program that takes commands. Sets NAME_in (its stdin) and NAME_proc
# (its Linux process, for `kill -9`); its events go to $LOGS/NAME.jsonl.
start() {
    local name=$1 fd f; shift
    # The new program must not hold the earlier ones' stdin open, or they never see EOF.
    exec {fd}> >(for f in "${FDS[@]}"; do exec {f}>&-; done; exec wine "$@" >"$LOGS/$name.jsonl" 2>"$LOGS/$name.err")
    printf -v "${name}_proc" %s $!
    printf -v "${name}_in" %s "$fd"
    FDS+=("$fd")
}
say() { local fd=${1}_in; shift; echo "$*" >&"${!fd}"; }
# finish NAME: EOF on its stdin.
finish() { local n=${1}_in; local fd=${!n}; exec {fd}>&-; }
# logged NAME JQ_FILTER [SECONDS]: waits until some event of NAME matches.
logged() {
    local end=$((SECONDS + ${3:-10}))
    until jq -e -s "any(.[]; $2)" "$LOGS/$1.jsonl" >/dev/null 2>&1; do
        ((SECONDS < end)) || return 1
        sleep 0.1
    done
}
# value NAME JQ_FILTER: from the last event that has it.
value() { jq -r -s "[.[] | $2 | select(. != null)] | last" "$LOGS/$1.jsonl"; }
probe() { wine "$BIN/probe.exe" "$@" 2>>"$LOGS/probe.err" | tee -a "$LOGS/probe.jsonl"; return "${PIPESTATUS[0]}"; }
ended() { local i; for i in {1..100}; do kill -0 "$1" 2>/dev/null || return 0; sleep 0.1; done; return 1; }

# ---------------------------------------------------------------- scenarios

scenario_selftest() {
    local shell_pid app_pid T='Quote " and \ và tiếng Việt' n

    start shell "$BIN/fake-shell.exe" --secondary 1
    logged shell '.event=="ready"' 120 || { fail "fake-shell started"; return; }
    shell_pid=$(value shell .pid)
    start app "$BIN/test-app.exe" --aumid Harness.Test --title "Harness one" --title "$T"
    logged app '.event=="ready"' 120 || { fail "test-app started"; return; }
    app_pid=$(value app .pid)

    echo "-- windows"
    check "Shell_TrayWnd is visible" probe wait 5000 visible class=Shell_TrayWnd "pid=$shell_pid"
    check "Shell_SecondaryTrayWnd is visible" probe wait 5000 visible class=Shell_SecondaryTrayWnd "pid=$shell_pid"
    check "test-app window is visible" probe wait 5000 visible "pid=$app_pid" "title=Harness one"
    check "quotes and Unicode survive arguments, window and JSON" probe wait 5000 visible "pid=$app_pid" "title=$T"
    probe snapshot >"$LOGS/snapshot.json"
    note "$(jq -c '{screen,work_area,appbar_state}' "$LOGS/snapshot.json")"
    note "tray windows, front to back: $(jq -c '[.windows[]|select(.class=="Shell_TrayWnd")|{pid,visible,rect}]' "$LOGS/snapshot.json") (fake-shell is $shell_pid)"

    echo "-- hide and show from another process"
    check "probe hides the bar" probe hide class=Shell_TrayWnd "pid=$shell_pid"
    check "fake-shell logged hidden" logged shell '.event=="hidden" and .class=="Shell_TrayWnd"'
    check "probe sees it hidden" probe wait 5000 hidden class=Shell_TrayWnd "pid=$shell_pid"
    n=$(jq -s '[.[]|select(.event=="shown" and .class=="Shell_TrayWnd")]|length' "$LOGS/shell.jsonl")
    check "probe shows the bar" probe show class=Shell_TrayWnd "pid=$shell_pid"
    check "fake-shell logged shown again" logged_count shell '.event=="shown" and .class=="Shell_TrayWnd"' $((n + 1))
    check "a wait that cannot come true fails" not probe wait 300 gone class=Shell_TrayWnd "pid=$shell_pid"

    echo "-- notification icon"
    say app icon-add First tip
    if logged shell '.event=="copydata" and .nim==0'; then
        pass "Shell_NotifyIcon reached fake-shell, layout: $(value shell .layout)"
        note "$(jq -c 'select(.event=="copydata")' "$LOGS/shell.jsonl" | head -1)"
        say app icon-change Second tip
        check "icon change reached fake-shell" logged shell '.event=="copydata" and .nim==1'
        say shell icon-click left
        check "test-app got the click" logged app '.event=="icon_message" and .mouse=="left_up" and .wparam==7'
        say app icon-remove
        check "icon removal reached fake-shell" logged shell '.event=="copydata" and .nim==2'
    else
        note "WINE DIFFERS: Shell_NotifyIcon did not reach fake-shell; test-app says:"
        note "$(jq -c 'select(.cmd=="icon-add First tip")' "$LOGS/app.jsonl")"
    fi

    echo "-- Explorer restart"
    say shell restart
    check "test-app received TaskbarCreated" logged app '.event=="taskbar_created"'
    check "fake-shell came back with new windows" logged_count shell '.event=="ready"' 2
    check "the bar is visible after the restart" probe wait 5000 visible class=Shell_TrayWnd "pid=$shell_pid"

    echo "-- test-app commands"
    say app title 0 Renamed window
    check "title" probe wait 5000 visible "pid=$app_pid" "title=Renamed window"
    say app fullscreen 0
    logged app '.cmd=="fullscreen 0"'
    check "fullscreen covers the screen" covers "$app_pid" "Renamed window"
    say app restore 0
    say app minimise 0
    logged app '.cmd=="minimise 0"'
    check "minimise" minimised "$app_pid" "Renamed window"
    say app restore 0
    say app close 1
    check "close" probe wait 5000 gone "pid=$app_pid" "title=$T"

    echo "-- what this Wine does with the rest (recorded, not checked)"
    say app flash 0
    say app progress 0 40
    say app overlay 0 on
    logged app '.cmd=="overlay 0 on"'
    probe autohide on >"$LOGS/autohide.json"
    sleep 1
    note "shell hook registered: $(value shell .shell_hook); hook messages: $(jq -c -s '[.[]|select(.event=="shellhook")|.code]|group_by(.)|map({code:.[0],n:length})' "$LOGS/shell.jsonl")"
    note "TaskbarButtonCreated received: $(jq -s 'any(.[];.event=="taskbar_button_created")' "$LOGS/app.jsonl")"
    note "app bar state: $(jq -c 'del(.event)' "$LOGS/autohide.json")"
    jq -c 'select(.cmd=="aumid-window" or .cmd=="aumid-process" or .cmd=="flash 0" or .cmd=="progress 0 40" or .cmd=="overlay 0 on")|del(.event)+{r:.event}' "$LOGS/app.jsonl" | sort -u | while read -r l; do note "$l"; done

    echo "-- endings"
    start victim "$BIN/test-app.exe" --title Victim
    check "a second test-app opens" probe wait 20000 visible "title=Victim"
    kill -9 "$victim_proc"
    check "kill -9 on its Linux process removes its window" probe wait 10000 gone "title=Victim"
    finish app
    finish shell
    check "test-app exits on EOF" ended "$app_proc"
    check "fake-shell exits on EOF" ended "$shell_proc"
    wine "$BIN/fake-shell.exe" --life 1 < <(sleep 20) >"$LOGS/life.jsonl" 2>/dev/null
    check "--life ends a program whose stdin stays open (exit code 3)" [ $? = 3 ]
}

# Records only: what an app does next to a stock bar, for 20 s.
scenario_try() {
    local p i
    start shell "$BIN/fake-shell.exe"
    logged shell '.event=="ready"' 120 || { fail "fake-shell started"; return; }
    p=$(value shell .pid)
    start liquid "$EXE"
    for i in 5 20; do
        sleep $((i == 5 ? 5 : 15))
        kill -0 "$liquid_proc" 2>/dev/null && note "after $i s: still running" || note "after $i s: ended"
        probe snapshot >"$LOGS/snapshot-$i.json"
        jq -c --argjson p "$p" '.windows[]|select(.pid==$p or .visible or (.class|test("^(Glassbar|Liquid)")))|{class,title,visible,rect,pid}' "$LOGS/snapshot-$i.json" | while read -r l; do note "$l"; done
    done
    note "fake-shell (pid $p) saw: $(jq -c -s 'group_by(.event)|map({(.[0].event):length})|add' "$LOGS/shell.jsonl")"
    note "stderr: $(tail -5 "$LOGS/liquid.err")"
}

scenario_tests() {
    wine "$EXE" --test-threads=1 2>&1 | tee "$LOGS/tests.log"
    return "${PIPESTATUS[0]}"
}

# >>> THE SCENARIO FOR THE REAL APP GOES HERE <<<
# Copy scenario_selftest's opening, then, with $EXE the app's Windows .exe:
#   1. start shell "$BIN/fake-shell.exe"; logged shell '.event=="ready"' 120; P=$(value shell .pid)
#   2. start liquid "$EXE"                                     (start app)
#   3. probe wait 15000 hidden class=Shell_TrayWnd "pid=$P"    (stock bar hidden)
#      and the same for Shell_SecondaryTrayWnd
#   4. kill -9 "$liquid_proc"                                   (kill app, no clean-up of its own)
#   5. probe wait 15000 visible class=Shell_TrayWnd "pid=$P"   (its guard gave the bar back)
#      and the same for Shell_SecondaryTrayWnd
# Always filter by fake-shell's pid: Wine's explorer.exe owns a hidden Shell_TrayWnd as well.
scenario_app() {
    echo "scenario 'app' is not written yet: see the comment above scenario_app in run.sh"
    return 77
}

not() { ! "$@"; }
logged_count() { local i; for i in {1..100}; do (($(jq -s "[.[]|select($2)]|length" "$LOGS/$1.jsonl") >= $3)) && return 0; sleep 0.1; done; return 1; }
one_window() { probe snapshot "pid=$1" "title=$2" | jq -e "$3"; }
covers() { local i; for i in {1..10}; do one_window "$1" "$2" '.screen as $s|.windows[0].rect==[0,0,$s[0],$s[1]]' && return 0; sleep 0.3; done; return 1; }
minimised() { local i; for i in {1..10}; do one_window "$1" "$2" '.windows[0].minimised' && return 0; sleep 0.3; done; return 1; }

# ---------------------------------------------------------------- inside Xvfb

if [ "${1:-}" = --inside ]; then
    LOGS=$2 EXE=${4:-}
    if [ ! -e "$READY" ]; then
        echo "-- creating the Wine prefix $WINEPREFIX"
        # Wine gives up waiting for its own set-up after 5 minutes, but the set-up goes on in the
        # background: on a slow disk, ask again until it is done. (Not `wineboot -u`: that starts it over.)
        end=$((SECONDS + BOOT_LIMIT))
        until timeout $((end - SECONDS)) wine cmd /c exit >>"$LOGS/wineboot.log" 2>&1; do
            ((SECONDS + 5 < end)) || { echo "FAIL wineboot (see $LOGS/wineboot.log)"; exit 1; }
            sleep 5
        done
        timeout 120 "$WINESERVER" -w
        touch "$READY"
        echo "-- prefix ready after $SECONDS s"
    fi
    "scenario_$3" || exit $?
    echo "$FAILS check(s) failed"
    exit $((FAILS > 0))
fi

# ---------------------------------------------------------------- outside

LIMIT=180
if [ "${1:-}" = --timeout ]; then LIMIT=${2:-}; shift 2; fi
SCENARIO=${1:-selftest}
[[ $LIMIT =~ ^[1-9][0-9]*$ ]] && declare -F "scenario_$SCENARIO" >/dev/null || { sed -n '4,8p' "$0"; exit 2; }
[ "$(realpath -m "$WINEPREFIX")" != "$(realpath -m ~/.wine)" ] || { echo "refusing to use ~/.wine"; exit 2; }
for p in fake-shell test-app probe; do [ -f "$BIN/$p.exe" ] || { echo "not built: $BIN/$p.exe"; exit 2; }; done

EXE=${2:+$(realpath "$2")}
[ "$SCENARIO" = selftest ] || [ -f "$EXE" ] || { echo "$SCENARIO needs an EXE that exists"; exit 2; }
mkdir -p "$RUNS" "$WINEPREFIX" || exit 1
exec 9>"$WINEPREFIX/.harness-lock"
flock -n 9 || { echo "another run is using $WINEPREFIX"; exit 75; }
# So that the clean-up below can only reach what this run started.
if "$WINESERVER" -k0 2>/dev/null; then echo "programs are already running in $WINEPREFIX; leaving them alone"; exit 75; fi

LOGS=$(mktemp -d "$RUNS/$SCENARIO-$(date +%H%M%S)-XXXX")
[ -e "$READY" ] || LIMIT=$((LIMIT + BOOT_LIMIT + 130))
# This prefix's wineserver was not running before, so everything it ends is ours.
stop_wine() { "$WINESERVER" -k 2>/dev/null; timeout 15 "$WINESERVER" -w; }
trap 'kill -TERM "$RUN" 2>/dev/null; wait "$RUN"; stop_wine; exit 130' INT TERM HUP
timeout -k 10 "$LIMIT" xvfb-run -a -s "-screen 0 1920x1080x24" bash "$0" --inside "$LOGS" "$SCENARIO" "$EXE" 9>&- &
RUN=$!
wait "$RUN"
CODE=$?
stop_wine
[ $CODE != 124 ] && [ $CODE != 137 ] || { echo "TIMED OUT after $LIMIT s"; CODE=124; }
echo "exit $CODE, logs in $LOGS"
exit $CODE
