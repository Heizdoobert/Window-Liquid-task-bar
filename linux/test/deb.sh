#!/bin/bash
# Usage: deb.sh DEB [install-24.04|install-26.04|gnome|all]
# Checks the package in throw-away Docker containers. Made for CI.
#   install-*  clean Ubuntu: install, file list, ldd, desktop files, lintian, remove
#   gnome      headless GNOME Shell 50 (./Dockerfile): liquid-dock-enable turns the dock
#              on once, and a dock switched off afterwards stays off
set -euo pipefail
[ $# -ge 1 ] && [ $# -le 2 ] || { echo "usage: $0 DEB [install-24.04|install-26.04|gnome|all]" >&2; exit 2; }
deb=$(readlink -f "$1")
[ -f "$deb" ] || { echo "no such file: $1" >&2; exit 2; }
check=${2:-all}
here=$(dirname "$(readlink -f "$0")")
linux=$(dirname "$here")
name=liquid-deb-$$-$RANDOM
trap 'docker rm -f "$name" >/dev/null 2>&1 || true' EXIT
trap 'exit 1' HUP INT TERM

# Every file the package must hold, one per line.
expected() {
    printf '%s\n' /usr/bin/liquid-mini /usr/share/applications/liquid-mini.desktop \
        /usr/libexec/liquid-dock-enable /etc/xdg/autostart/liquid-dock-enable.desktop \
        /usr/share/doc/liquid-taskbar/copyright
    for file in "$linux/liquid-dock@heizdoobert"/*; do
        echo "/usr/share/gnome-shell/extensions/liquid-dock@heizdoobert/${file##*/}"
    done
}

# The check's script reaches `bash -s` on stdin, which its children inherit: one that reads it
# leaves bash to end early with 0. So a check passes only when its last PASS line was printed.
must_print() {
    local want=$1
    shift
    "$@" | awk -v want="$want" '{ print; fflush() } index($0, want) == 1 { seen = 1 }
        END { if (!seen) { print "FAIL ended before: " want; exit 1 } }'
}

install_check() {
    echo "== install on ubuntu:$1"
    must_print 'PASS install' docker run --rm -i --name "$name" -e DEBIAN_FRONTEND=noninteractive \
        -e EXPECTED="$(expected | LC_ALL=C sort)" -v "$deb:/liquid.deb:ro" "ubuntu:$1" bash -s <<'INSIDE'
set -euo pipefail
apt-get update -q </dev/null
apt-get install -y -q --no-install-recommends /liquid.deb </dev/null
apt-get install -y -q --no-install-recommends desktop-file-utils lintian </dev/null

diff <(echo "$EXPECTED") <(dpkg -L liquid-taskbar | while read -r p; do
    [ -d "$p" ] || echo "$p"; done | LC_ALL=C sort)
while read -r p; do [ -s "$p" ] || { echo "missing: $p"; exit 1; }; done <<<"$EXPECTED"
[ -x /usr/bin/liquid-mini ] && [ -x /usr/libexec/liquid-dock-enable ]
libs=$(ldd /usr/bin/liquid-mini)
if grep 'not found' <<<"$libs"; then exit 1; fi
desktop-file-validate /usr/share/applications/liquid-mini.desktop \
    /etc/xdg/autostart/liquid-dock-enable.desktop
# The two copyright tags: that file is the licence texts verbatim, not Debian's format.
# no-changelog: the package ships none; changes are in the GitHub release.
tags=copyright-file-contains-full-apache-2-license,copyright-not-using-common-license-for-apache2
lintian --allow-root --fail-on error --suppress-tags "$tags,no-changelog" /liquid.deb

apt-get remove -y -q liquid-taskbar </dev/null
conffile=/etc/xdg/autostart/liquid-dock-enable.desktop
while read -r p; do
    if [ "$p" = "$conffile" ]; then [ -e "$p" ] || { echo "conffile gone: $p"; exit 1; }
    elif [ -e "$p" ]; then echo "left after remove: $p"; exit 1
    fi
done <<<"$EXPECTED"
echo "PASS install"
INSIDE
}

gnome_check() {
    echo "== liquid-dock-enable in headless GNOME Shell"
    docker build -q -t liquid-dock-test:deb "$here"
    # The image's user has no root: install as root, run GNOME as that user.
    must_print 'PASS no JavaScript error from the dock' \
        docker run --rm -i --name "$name" --user root -e DEBIAN_FRONTEND=noninteractive \
        -v "$deb:/liquid.deb:ro" -v "$here:/test:ro" liquid-dock-test:deb bash -s <<'INSIDE'
set -euo pipefail
apt-get update -q </dev/null
apt-get install -y -q --no-install-recommends /liquid.deb </dev/null
setcap -r /usr/bin/gnome-shell 2>/dev/null || true
cat > /tmp/check.py <<'PY'
import os
import subprocess
import sys
import time

from gi.repository import Gio, GLib

out, shell_pid = sys.argv[2], sys.argv[3]
UUID = 'liquid-dock@heizdoobert'
EXT = f'Main.extensionManager.lookup("{UUID}")'
bus = Gio.bus_get_sync(Gio.BusType.SESSION)


def js(code):
    ok, result = bus.call_sync('org.gnome.Shell', '/org/gnome/Shell', 'org.gnome.Shell', 'Eval',
                               GLib.Variant('(s)', (code,)), None, 0, 15000, None).unpack()
    if not ok:
        raise RuntimeError(result)
    return result


def wait(probe, seconds=60):
    end = time.monotonic() + seconds
    last = None
    while time.monotonic() < end:
        try:
            if probe():
                return True
        except Exception as error:
            last = error
        time.sleep(0.5)
    print('timed out:', last)
    return False


def check(name, passed):
    print('PASS' if passed else 'FAIL', name, f'(state {js(EXT + "?.state ?? null")})', flush=True)
    if not passed:
        sys.exit(1)


def enable_script():
    subprocess.run(['/usr/libexec/liquid-dock-enable'], check=True)


def active():
    return js(f'{EXT}?.state') == '1'


if not wait(lambda: js('1 + 1') == '2' and js('Main.layoutManager._startingUp') == 'false'):
    sys.exit(3)
check('listed from /usr/share', wait(lambda: js(f'{EXT}.path').startswith('"/usr/share/')))
check('off before the script', not active())
enable_script()
check('on after the script', wait(active, 30))
subprocess.run(['gnome-extensions', 'disable', UUID], check=True)
check('off when switched off', wait(lambda: not active(), 30))
enable_script()
time.sleep(3)
check('stays off at the next sign-in', not active())
with open(os.path.join(out, 'shell.log'), errors='replace') as file:
    log = file.read()
# As in ../check.py: the shell names the extension's file in the stack of its errors.
check('no JavaScript error from the dock', f'extensions/{UUID}/' not in log)
PY
# run.sh enables only the probe extension, so the packaged dock starts listed and off.
if ! runuser -u tester -- env CHECK=/tmp/check.py timeout 600 \
    bash /test/run.sh /test/hello@liquid /home/tester/out; then
    cat /home/tester/out/shell.log || true
    exit 1
fi
INSIDE
}

case $check in
    install-24.04) install_check 24.04 ;;
    install-26.04) install_check 26.04 ;;
    gnome) gnome_check ;;
    all) install_check 24.04; install_check 26.04; gnome_check ;;
    *) echo "unknown check: $check" >&2; exit 2 ;;
esac
