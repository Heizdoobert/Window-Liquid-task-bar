#!/bin/bash
# Runs one scenario of the liquid-taskbar harness: one Xvfb session, one Wine prefix.
#
#   run.sh [--timeout SECS] [SCENARIO [EXE]]
#     selftest     the harness alone (default)
#     try EXE      EXE next to fake-shell for 20 s: records how far it gets
#     tests EXE    EXE is a Rust test executable: runs it, one test at a time
#     app EXE      the real app hides fake-shell's bars, and they come back however it ends
#
# Exit code: 0 no check failed (SKIP lines name what this Wine cannot show: those are not passed),
# 1 a check failed, 2 usage, 75 the prefix is in use, 124 timed out; `tests` gives the test
# executable's own code.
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
SKIPS=0
FDS=()
note() { echo "     $*"; }
pass() { echo "ok   $*"; }
fail() { echo "FAIL $*"; FAILS=$((FAILS + 1)); }
skip() { echo "SKIP $*"; SKIPS=$((SKIPS + 1)); }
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
probe() { timeout 60 wine "$BIN/probe.exe" "$@" 2>>"$LOGS/probe.err" | tee -a "$LOGS/probe.jsonl"; return "${PIPESTATUS[0]}"; }
ended() { local end=$((SECONDS + ${2:-10})); while kill -0 "$1" 2>/dev/null; do ((SECONDS < end)) || return 1; sleep 0.1; done; }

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

# Starts fake-shell as explorer.exe: the app may leave other programs' Shell_TrayWnd alone.
start_stock() {
    cp "$BIN/fake-shell.exe" "$LOGS/explorer.exe"
    start shell "$LOGS/explorer.exe" --life 600
    logged shell '.event=="ready"' 120 || { fail "fake-shell started"; return 1; }
    STOCK=$(value shell .pid)
}

# Records only: what an app does next to a stock bar, for 20 s.
scenario_try() {
    local p i
    start_stock || return
    p=$STOCK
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
    # taskband's roundtrip test runs only when asked; under Wine it cannot take over a real taskbar.
    LIQUID_TASKBAND_LIVE_TEST=1 wine "$EXE" --test-threads=1 2>&1 | tee "$LOGS/tests.log"
    return "${PIPESTATUS[0]}"
}

# How the app can end, and that each gives the bars back. Always filter by fake-shell's pid:
# Wine's explorer.exe owns a hidden Shell_TrayWnd as well.
scenario_app() {
    local on off guards dock i
    start_stock || return
    # Known start: auto-hide off, nothing saved by an earlier run.
    find "$WINEPREFIX/drive_c/users" -name taskbar.txt -delete
    probe autohide on >"$LOGS/autohide.json"
    on=$(jq .after "$LOGS/autohide.json")
    probe autohide off >"$LOGS/autohide.json"
    off=$(jq .after "$LOGS/autohide.json")
    BEFORE=$off
    [ "$on" != "$off" ] && KEEPS_STATE=1 || KEEPS_STATE=

    echo "-- normal quit"
    start_app || return
    # The dock comes once the graphics are up; or this Wine says that it has none.
    dock=missing
    for i in {1..20}; do
        probe wait 500 visible class=GlassbarBar >/dev/null && dock=shown && break
        grep -q 'fixme:dcomp:DCompositionCreateDevice' "$LOGS/liquid.err" && dock=impossible && break
    done
    if [ $dock = impossible ]; then
        skip "the dock is on screen; quitting normally: this Wine has no DirectComposition (DCompositionCreateDevice gives E_NOTIMPL), so the app gives up before its message loop"
        check "the app that cannot start ends by itself" ended "$liquid_proc" 60
    else
        check "the dock is on screen" [ $dock = shown ]
        check "asked to close, as Uninstall does" probe close class=Glassbar
        check "the app ends" ended "$liquid_proc" 15
    fi
    given_back

    echo "-- only the main process killed"
    start_app || return
    check "it was running when killed" kill -9 "$liquid_proc"
    given_back

    echo "-- main process and guard killed, then --restore"
    start_app || return
    for i in {1..50}; do guards=$(guard_procs); [ -n "$guards" ] && break; sleep 0.1; done
    check "a guard was running" [ -n "$guards" ]
    check "both were running when killed" kill -9 "$liquid_proc" $guards
    sleep 2 # a guard takes 0.8 s to act
    check "nobody gave the bars back" bars hidden
    check "--restore succeeds" timeout 60 wine "$EXE" --restore
    given_back
}

start_app() {
    # Whatever the last part left behind, start from visible bars and nothing saved.
    find "$WINEPREFIX/drive_c/users" -name taskbar.txt -delete
    say shell show
    bar_events shown 10 >/dev/null
    # The one Wine message that explains a missing dock, whatever WINEDEBUG the caller has.
    WINEDEBUG=fixme+dcomp start liquid "$EXE" --log
    # From fake-shell's events: a probe takes longer to start than some Wines let the app live.
    check "both bars are hidden" bar_events hidden 60
    check "their auto-hide setting ($BEFORE) is saved" [ "$(cat "$(saved)" 2>/dev/null)" = "$BEFORE" ]
    kill -0 "$liquid_proc" 2>/dev/null || { fail "the app is running"; return 1; }
}
given_back() {
    check "both bars are back" bars visible
    check "the saved setting was used up" gone_file
    if [ "$KEEPS_STATE" ]; then
        check "auto-hide is as before" [ "$(probe snapshot class=Shell_TrayWnd | jq .appbar_state)" = "$BEFORE" ]
    else
        skip "auto-hide is as before: this Wine ignores ABM_SETSTATE and always answers $BEFORE"
    fi
}
saved() { find "$WINEPREFIX/drive_c/users" -name taskbar.txt; }
gone_file() { local i; for i in {1..50}; do [ -z "$(saved)" ] && return 0; sleep 0.1; done; return 1; }
bars() { probe wait 15000 "$1" class=Shell_TrayWnd "pid=$STOCK" && probe wait 15000 "$1" class=Shell_SecondaryTrayWnd "pid=$STOCK"; }
# bar_events hidden|shown SECONDS: the last event of each bar.
bar_events() { local end=$((SECONDS + $2)); until jq -e -s --arg e "$1" '[.[]|select(.event=="shown" or .event=="hidden")]|group_by(.class)|length==2 and all(.[];last.event==$e)' "$LOGS/shell.jsonl"; do ((SECONDS < end)) || return 1; sleep 0.1; done; }
# The app's guard processes in this prefix.
guard_procs() { local p; for p in $(pgrep -f -- ' --guard [0-9]+'); do grep -qzxF "WINEPREFIX=$WINEPREFIX" "/proc/$p/environ" 2>/dev/null && echo "$p"; done; }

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
    # Wine gives its desktop process 10 s to start; on a slow disk the first program fails for that.
    for _ in {1..6}; do probe snapshot class=none >/dev/null && break; done
    "scenario_$3" || exit $?
    echo "$FAILS check(s) failed, $SKIPS skipped"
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
