#!/bin/sh
# Every crate that cargo links into a shipped program is listed in its licence file.
# Run from the repository root: sh licenses/check.sh  (exit 0 ok, 1 crates missing, 2 cargo failed)
# Needs cargo only. How to regenerate the files: THIRD-PARTY-NOTICES.md.
dir=$(dirname "$0")
status=0

check() { # FILE TARGET PACKAGE_ARGS...
    file=$dir/$1 target=$2
    shift 2
    tree=$(cargo tree --locked -e normal --prefix none --target "$target" "$@") || exit 2
    listed=$(tr -d '\r' < "$file" | sed -n '/^Crates$/,/^Licence texts$/p' | cut -d' ' -f1,2)
    # Our own crates are covered by LICENSE.
    for crate in $(printf '%s\n' "$tree" | tr -d '\r' |
        awk 'NF && $1 !~ /^(glassbar|liquid-mini|liquid-look|liquid-taskband)$/ { print $1 "@" $2 }' | sort -u); do
        name="${crate%@*} ${crate#*@}"
        if ! printf '%s\n' "$listed" | grep -qxF "$name"; then
            echo "${file##*/}: missing $name"
            status=1
        fi
    done
}

check crates-windows.txt x86_64-pc-windows-gnu -p glassbar -p liquid-mini
check crates-linux.txt x86_64-unknown-linux-gnu -p liquid-mini
exit $status
