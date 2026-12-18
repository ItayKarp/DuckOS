#!/bin/bash
# Copies every flash partition of the player to this computer over ADB.
#
#   os/backup/dump-partitions.sh <output folder>
#
# Nothing is written to the player's flash. Each partition is read with
# nanddump in pieces into the player's RAM disk (/tmp), pulled over ADB, and
# the piece is compared by MD5 on both sides before it is kept. When a
# partition is complete it is read a second time on the player and the MD5 of
# that whole read is compared with the copy here.
#
# Bad blocks are written as 0xFF (--bb=padbad), so every file is exactly as
# long as its partition and offsets inside it are flash offsets.
#
# The stock adbd is old: `adb shell` does not pass exit codes back and
# `adb exec-out` does not work, which is why this goes through files in /tmp.
#
# Needs: adb, and on the player nanddump and md5sum (the stock system has both).
# Set ANDROID_SERIAL if more than one device is attached.

set -euo pipefail

out=${1:?usage: dump-partitions.sh <output folder>}
piece=$((2 * 1024 * 1024))
remote=/tmp/dacos_piece.bin
tries=5

mkdir -p "$out"
if [ -n "$(ls -A "$out")" ]; then
    echo "error: $out is not empty" >&2
    exit 1
fi

# adb reads this script's standard input unless told not to, which would
# swallow the partition list the loop below is reading.
sh_remote() { adb shell "$1" < /dev/null | tr -d '\r'; }

who=$(sh_remote 'id -u')
if [ "$who" != "0" ]; then
    echo "error: the ADB shell is not root (id -u gave '$who')" >&2
    exit 1
fi

sh_remote 'cat /proc/mtd' > "$out/proc-mtd.txt"
sh_remote 'cat /proc/cmdline' > "$out/proc-cmdline.txt"
cat "$out/proc-mtd.txt"
echo

local_md5() {
    if command -v md5 > /dev/null; then md5 -q "$1"; else md5sum "$1" | cut -d' ' -f1; fi
}

grep '^mtd[0-9]' "$out/proc-mtd.txt" | while read -r dev size _ name; do
    n=${dev#mtd}
    n=${n%:}
    name=${name//\"/}
    total=$((16#$size))
    file="$out/mtd${n}_${name}.bin"
    : > "$file"
    offset=0
    while [ "$offset" -lt "$total" ]; do
        length=$((total - offset))
        [ "$length" -gt "$piece" ] && length=$piece
        ok=0
        for attempt in $(seq 1 $tries); do
            theirs=$(sh_remote "rm -f $remote; nanddump -q --bb=padbad -s $offset -l $length -f $remote /dev/mtd$n < /dev/null && md5sum $remote" | awk '{print $1}')
            rm -f "$out/.piece"
            adb pull "$remote" "$out/.piece" < /dev/null > /dev/null 2>&1 || true
            if [ -f "$out/.piece" ] && [ "$(stat -f %z "$out/.piece" 2>/dev/null || stat -c %s "$out/.piece")" = "$length" ] \
                && [ -n "$theirs" ] && [ "$(local_md5 "$out/.piece")" = "$theirs" ]; then
                ok=1
                break
            fi
            echo "  mtd$n at $offset: attempt $attempt did not match, reading again" >&2
        done
        if [ "$ok" != 1 ]; then
            echo "error: mtd$n at offset $offset could not be copied" >&2
            exit 1
        fi
        cat "$out/.piece" >> "$file"
        offset=$((offset + length))
    done
    rm -f "$out/.piece"
    sh_remote "rm -f $remote" > /dev/null

    # A second, whole read on the player, compared with the copy here.
    again=$(sh_remote "nanddump -q --bb=padbad -a /dev/mtd$n < /dev/null 2>/dev/null | md5sum" | awk '{print $1}')
    mine=$(local_md5 "$file")
    if [ "$again" = "$mine" ]; then
        check="second read on the player matches"
    else
        check="SECOND READ DIFFERS (player $again)"
    fi
    printf 'mtd%s %-9s %9d bytes  md5 %s  %s\n' "$n" "$name" "$total" "$mine" "$check"
done

(cd "$out" && shasum -a 256 mtd*.bin > SHA256SUMS)
echo
cat "$out/SHA256SUMS"
