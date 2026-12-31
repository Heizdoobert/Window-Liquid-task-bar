#!/bin/sh
# Usage: build-deb.sh BINARY VERSION OUT_DIR
# Makes OUT_DIR/liquid-taskbar_VERSION_amd64.deb from a built liquid-mini. Strips nothing.
set -eu
[ $# -eq 3 ] || { echo "usage: $0 BINARY VERSION OUT_DIR" >&2; exit 2; }
linux=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
repo=$(dirname "$linux")
uuid=liquid-dock@heizdoobert

die() { echo "build-deb: $*" >&2; exit 1; }
need() { [ -f "$1" ] && [ -s "$1" ] || die "missing or empty: $1"; }

need "$1"
binary=$(realpath -- "$1")
version=$2
case $version in [0-9]*) ;; *) die "bad version: $version" ;; esac
dpkg --validate-version "$version" || die "bad version: $version"
for file in "$linux/liquid-mini.desktop" "$linux/liquid-dock-enable" \
    "$linux/liquid-dock-enable.desktop" "$linux/$uuid/metadata.json" "$linux/$uuid/extension.js" \
    "$repo/LICENSE" "$repo/THIRD-PARTY-NOTICES.md" "$repo/licenses/crates-linux.txt"; do
    need "$file"
done

# The commit's time, so the same commit gives the same timestamps in the package.
if [ -z "${SOURCE_DATE_EPOCH:-}" ]; then
    SOURCE_DATE_EPOCH=$(git -C "$repo" log -1 --format=%ct) || die "set SOURCE_DATE_EPOCH"
fi
export SOURCE_DATE_EPOCH

umask 022
mkdir -p -- "$3"
out=$(realpath -- "$3")
work=$(mktemp -d "$out/.deb.XXXXXX")
trap 'rm -rf "$work"' EXIT
trap 'exit 1' HUP INT TERM
root=$work/root

install -D -m 755 "$binary" "$root/usr/bin/liquid-mini"
install -D -m 644 "$linux/liquid-mini.desktop" "$root/usr/share/applications/liquid-mini.desktop"
for file in "$linux/$uuid"/*; do
    install -D -m 644 "$file" "$root/usr/share/gnome-shell/extensions/$uuid/${file##*/}"
done
install -D -m 755 "$linux/liquid-dock-enable" "$root/usr/libexec/liquid-dock-enable"
install -D -m 644 "$linux/liquid-dock-enable.desktop" \
    "$root/etc/xdg/autostart/liquid-dock-enable.desktop"
doc=$root/usr/share/doc/liquid-taskbar
mkdir -p "$doc"
cat "$repo/LICENSE" "$repo/THIRD-PARTY-NOTICES.md" "$repo/licenses/crates-linux.txt" > "$doc/copyright"

# dpkg-shlibdeps wants a debian/control in the current folder.
mkdir "$work/debian"
printf 'Source: liquid-taskbar\n\nPackage: liquid-taskbar\nArchitecture: amd64\n' > "$work/debian/control"
shlibs=$(cd "$work" && dpkg-shlibdeps -O "$root/usr/bin/liquid-mini")
depends=$(printf '%s\n' "$shlibs" | sed -n 's/^shlibs:Depends=//p')
[ -n "$depends" ] || die "dpkg-shlibdeps found no dependencies"
depends="$depends, gstreamer1.0-plugins-base, gstreamer1.0-plugins-good, gstreamer1.0-plugins-bad, xdg-utils"

mkdir "$root/DEBIAN"
size=$(du -ks --apparent-size "$root/usr" | cut -f1)
cat > "$root/DEBIAN/control" <<CONTROL
Package: liquid-taskbar
Version: $version
Architecture: amd64
Maintainer: Heizdoobert <147192155+Heizdoobert@users.noreply.github.com>
Installed-Size: $size
Depends: $depends
Section: sound
Priority: optional
Homepage: https://github.com/Heizdoobert/Window-Liquid-task-bar
Description: Liquid dock and a mini player for YouTube Music (unofficial)
 Log out and in once after installing.
 The dock needs GNOME Shell 50 (Ubuntu 26.04).
 .
 Liquid dock, a GNOME Shell extension: a bottom strip with your pinned and
 running apps and what is playing. On other GNOME versions only the mini
 player works.
 .
 Liquid mini, a small window for YouTube Music that keeps playing when it is
 closed. It is unofficial: not made or endorsed by YouTube or Google.
CONTROL
echo /etc/xdg/autostart/liquid-dock-enable.desktop > "$root/DEBIAN/conffiles"
(cd "$root" && find usr etc -type f -print0 | LC_ALL=C sort -z | xargs -0 md5sum) > "$root/DEBIAN/md5sums"
chmod 644 "$root/DEBIAN/control" "$root/DEBIAN/conffiles" "$root/DEBIAN/md5sums"

deb=$out/liquid-taskbar_${version}_amd64.deb
dpkg-deb --root-owner-group --build "$root" "$deb"
