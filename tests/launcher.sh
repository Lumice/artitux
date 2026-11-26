#!/usr/bin/env bash
# Exercise the installed launcher with a local build in an isolated home.
set -euo pipefail
library=$(realpath "${1:?pass the built Artitux.so}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cat > "$work/curl" <<'STUB'
#!/bin/sh
[ "$1" = -fsSL ] && [ "$3" = -o ] || exit 1
cp "$LOCAL_ARTITUX_SO" "$4"
STUB
cat > "$work/gamescope" <<'STUB'
#!/bin/sh
printf '%s\n' "$LD_PRELOAD"
STUB
chmod +x "$work/curl" "$work/gamescope"
env -u LD_PRELOAD HOME="$work" PATH="$work:$PATH" ARTITUX_VERSION=test \
    LOCAL_ARTITUX_SO="$library" bash install.sh >/dev/null
installed="$work/.local/share/artitux/Artitux.so"
ln -s "$installed" "$work/gameoverlayrenderer.so"
actual=$(env -u WINEPREFIX ARTITUX_UMIP=0 ARTITUX_XCR0=0 \
    LD_PRELOAD="libm.so.6 $work/gameoverlayrenderer.so:$installed libdl.so.2" \
    "$work/.local/bin/artitux" "$work/gamescope")
expected="$installed:libm.so.6:libdl.so.2"
if [[ "$actual" != "$expected" ]]; then
    printf 'expected %s, got %s\n' "$expected" "$actual" >&2
    exit 1
fi

# An ordinary exec with the default library should leave unused FDs free.
env -u WINEPREFIX LD_PRELOAD="$installed" sh -c '
    test ! -e /proc/self/fd/67 && test ! -e /proc/self/fd/69
' 67<&- 69<&-
