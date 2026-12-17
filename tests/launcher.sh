#!/usr/bin/env bash
# Exercise the installed launcher with a local build in an isolated home.
set -euo pipefail
library=$(realpath "${1:?pass the built Artitux.so}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cat > "$work/curl" <<'STUB'
#!/bin/sh
[ "$1" = -fsSL ] || exit 1
case "$2" in
    *.manifest)
        if [ -n "${BAD_MANIFEST-}" ]; then echo invalid; exit 0; fi
        sum=$(sha256sum < "$LOCAL_ARTITUX_SO")
        echo "${sum%% *} $(stat -c %s "$LOCAL_ARTITUX_SO")"
        exit 0 ;;
esac
[ "$3" = -o ] || exit 1
cp "$LOCAL_ARTITUX_SO" "$4"
STUB
cat > "$work/gamescope" <<'STUB'
#!/bin/sh
printf '%s\n' "$LD_PRELOAD"
STUB
chmod +x "$work/curl" "$work/gamescope"
env -u LD_PRELOAD HOME="$work" PATH="$work:$PATH" ARTITUX_VERSION=test \
    LOCAL_ARTITUX_SO="$library" bash install.sh >/dev/null
alias_path="$work/.local/share/artitux/Artitux.so"
installed=$(realpath "$alias_path")
test "$installed" != "$alias_path"
cp "$work/.local/bin/artitux" "$work/saved-wrapper"
reject_upgrade() {
    if env -u LD_PRELOAD HOME="$work" PATH="$work:$PATH" ARTITUX_VERSION=broken \
        LOCAL_ARTITUX_SO="$1" BAD_MANIFEST="${2-}" bash install.sh >"$work/install.log" 2>&1; then
        echo "accepted invalid upgrade" >&2
        exit 1
    fi
    cmp "$library" "$installed"
    cmp "$work/saved-wrapper" "$work/.local/bin/artitux"
}
# Inject failure immediately before the launcher publication point.
cat > "$work/mv" <<'STUB'
#!/usr/bin/env bash
if [[ ${!#} == */.local/bin/artitux ]]; then exit 73; fi
exec /bin/mv "$@"
STUB
chmod +x "$work/mv"
cp "$library" "$work/update.so"
printf x >> "$work/update.so"
reject_upgrade "$work/update.so"
test "$(realpath "$alias_path")" = "$installed"
rm "$work/mv"
# Concurrent installers must publish a matching launcher and direct link.
upgrade() {
    env -u LD_PRELOAD HOME="$work" PATH="$work:$PATH" ARTITUX_VERSION=test \
        LOCAL_ARTITUX_SO="$1" bash install.sh >/dev/null
}
upgrade "$library" &
first=$!
upgrade "$work/update.so" &
second=$!
wait "$first"
wait "$second"
test "$(realpath "$alias_path")" = "$("$work/.local/bin/artitux" --version | sed -n 's/^library: //p')"
upgrade "$library"
printf '\177ELF' > "$work/short"
reject_upgrade "$work/short"
reject_upgrade "$library" yes
reject_upgrade /bin/true
cp "$work/short" "$installed"
if ARTITUX_XCR0=0 "$work/.local/bin/artitux" --check > "$work/broken-status"; then exit 1; fi
grep -Eq '^  library +FAIL .*checksum' "$work/broken-status"
cp "$library" "$installed"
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

# A GUID under a different key must not suppress the target key's first write.
mkdir "$work/prefix"
reg="$work/prefix/system.reg"
cat > "$reg" <<'REG'
WINE REGISTRY Version 2

[System\\CurrentControlSet\\Control\\IDConfigDB\\Hardware Profiles\\0001] 42
[Unrelated]
"HwProfileGuid"="elsewhere"
REG
for pass in 1 2; do
    env -u ARTITUX_HWPROFILE WINEPREFIX="$work/prefix" LD_PRELOAD="$installed" /bin/true
    test "$(grep -c '^"HwProfileGuid"=' "$reg")" -eq 2
done

# Run the generated wrapper against synthetic module status and CPU flags.
mkdir -p "$work/modules/artitux_kmod"
printf 'flags : umip avx avx512f cpuid_fault\n' > "$work/cpuinfo"
sed -e "s|/sys/module/|$work/modules/|g" -e "s|/dev/artitux|$work/device|g" \
    -e "s|/proc/cpuinfo|$work/cpuinfo|g" "$work/.local/bin/artitux" > "$work/check"
check_status() {
    env -u ARTITUX_UMIP -u ARTITUX_XCR0 -u ARTITUX_VBS20 "$@" sh "$work/check" --check > "$work/status" || :
}
printf 'abi=1 umip=0 xcr0_hook=0 xcr0_native=0\n' > "$work/device"
check_status
grep -Eq '^  UMIP +FAIL ' "$work/status"
grep -Eq '^  XCR0 +info ' "$work/status"
printf 'abi=1 umip=1 xcr0_hook=1 xcr0_native=0\n' > "$work/device"
check_status
grep -Eq '^  UMIP +ok ' "$work/status"
grep -Eq '^  XCR0 +ok ' "$work/status"
# Historical misses remain visible but do not invalidate the current probe.
params="$work/modules/artitux_kmod/parameters"
mkdir -p "$params"
for counter in unhandled_returns switch_fpu_missed; do
    echo 1 > "$params/$counter"
    printf 'abi=1 umip=1 xcr0_hook=1 xcr0_native=0\n' > "$work/device"
    check_status
    grep -Eq "^  history +info +.*$counter=1" "$work/status"
    grep -Eq '^  XCR0 +ok ' "$work/status"
    echo 0 > "$params/$counter"
done
# Probing host programs must never initialize an inherited Wine prefix.
printf 'WINE REGISTRY Version 2\n' > "$reg"
cp "$reg" "$work/original.reg"
printf 'abi=1 umip=1 xcr0_hook=1 xcr0_native=0\n' > "$work/device"
check_status -u ARTITUX_HWPROFILE WINEPREFIX="$work/prefix"
grep -Eq '^  XCR0 +ok ' "$work/status"
cmp "$reg" "$work/original.reg"
mkdir "$work/change"
printf '#!/bin/sh\necho 1 > "%s/unhandled_returns"\n' "$params" > "$work/change/python3"
chmod +x "$work/change/python3"
printf 'abi=1 umip=1 xcr0_hook=1 xcr0_native=0\n' > "$work/device"
check_status PATH="$work/change:$PATH"
grep -Eq '^  XCR0 +unknown .*unhandled_returns' "$work/status"
echo 0 > "$params/unhandled_returns"
mkdir "$work/failed"
printf '#!/bin/sh\nexit 127\n' > "$work/failed/python3"
chmod +x "$work/failed/python3"
printf 'abi=1 umip=1 xcr0_hook=1 xcr0_native=0\n' > "$work/device"
check_status PATH="$work/failed:$PATH"
grep -Eq '^  XCR0 +unknown +python3 exited with status 127' "$work/status"
# Host programs that die with SIGILL under XCR0 = 0x7 (x86-64-v4/znver4 builds).
mkdir "$work/sigill"
printf '#!/bin/sh\nkill -ILL $$\n' > "$work/sigill/bash"
chmod +x "$work/sigill/bash"
printf 'abi=1 umip=1 xcr0_hook=1 xcr0_native=0\n' > "$work/device"
check_status PATH="$work/sigill:$PATH"
grep -Eq '^  XCR0 +info +bash crashes \(SIGILL\)' "$work/status"
test "$(cat "$work/device")" = xcr0
# With a sysroot the same host reports ready, unless NVIDIA changed since.
mkdir -p "$work/sysroot"
printf 'built=test\nnvidia=\n' > "$work/sysroot/.artitux-sysroot"
printf 'abi=1 umip=1 xcr0_hook=1 xcr0_native=0\n' > "$work/device"
check_status PATH="$work/sigill:$PATH" ARTITUX_SYSROOT="$work/sysroot"
grep -Eq '^  sysroot +FAIL +missing libc' "$work/status"
mkdir -p "$work/sysroot/usr/"{lib,lib32}
for arch in lib lib32; do echo libc > "$work/sysroot/usr/$arch/libc.so.6"; done
mkdir -p "$work/modules/nvidia"
echo 600 > "$work/modules/nvidia/version"
printf 'abi=1 umip=1 xcr0_hook=1 xcr0_native=0\n' > "$work/device"
check_status ARTITUX_SYSROOT="$work/sysroot"
grep -Eq '^  sysroot +FAIL .*NVIDIA' "$work/status"
rm "$work/modules/nvidia/version"
printf 'abi=1 umip=1 xcr0_hook=1 xcr0_native=0\n' > "$work/device"
check_status PATH="$work/sigill:$PATH" ARTITUX_SYSROOT="$work/sysroot"
grep -Eq '^  XCR0 +ok +.*generic libraries'  "$work/status"
printf 'abi=1 umip=1 xcr0_hook=1 xcr0_native=0\n' > "$work/device"
check_status PATH="$work/sigill:$PATH" ARTITUX_SYSROOT=0
grep -Eq "^  XCR0 +info +.*'artitux --sysroot'" "$work/status"

# A VBS 2.0 launch with a sysroot arms only UMIP here, hands the sysroot to
# pressure-vessel, asks Artitux.so to arm XCR0 in the container, and drops
# host preloads.
printf 'abi=1 umip=1 xcr0_hook=1 xcr0_native=0\n' > "$work/device"
late=$(env -u WINEPREFIX -u ARTITUX_UMIP -u ARTITUX_VBS20 ARTITUX_XCR0=1 \
    ARTITUX_SYSROOT="$work/sysroot" LD_PRELOAD="/usr/lib/libhost.so:$work/keep.so" \
    sh "$work/check" sh -c 'printf "%s|%s|%s" "$PRESSURE_VESSEL_GRAPHICS_PROVIDER" "$ARTITUX_XCR0_LATE" "$LD_PRELOAD"' 2>/dev/null)
test "$late" = "$work/sysroot|1|$installed:$work/keep.so"
test "$(cat "$work/device")" = umip
# Faugus appends its tools after the user's launch arguments.
mkdir "$work/tools"
cat > "$work/tools/mangohud" <<'STUB'
#!/bin/sh
echo "host wrapper: $*"
STUB
cat > "$work/tools/gamemoderun" <<'STUB'
#!/bin/sh
export GAME_MODE_TEST=1 LD_PRELOAD="libm.so.6:$LD_PRELOAD"
exec "$@"
STUB
cat > "$work/tools/game" <<'STUB'
#!/bin/sh
if [ "${GAME_MODE_TEST-}" = 1 ]; then
    case "$LD_PRELOAD" in libm.so.6:*) exit 1 ;; /*/Artitux.so) ;; *) exit 1 ;; esac
fi
printf '%s|%s|%s|%s'  "${MANGOHUD-}" "${GAME_MODE_TEST-}" "$#" "$1"
STUB
chmod +x "$work/tools/"*
run_tools() {
    env -u MANGOHUD -u GAME_MODE_TEST PATH="$work/tools:$PATH" ARTITUX_XCR0=1 \
        ARTITUX_SYSROOT="$work/sysroot" sh "$work/check" "$@"
}
test "$(run_tools mangohud game 'a b' 2>"$work/old-root")" = '1||1|a b'
grep -q 'add the MangoHud' "$work/old-root"
test "$(run_tools "$work/tools/gamemoderun" "$work/tools/mangohud" --dlsym game 'a b' 2>/dev/null)" = '1|1|1|a b'
test "$(run_tools mangohud gamemoderun game 'a b' 2>/dev/null)" = '1|1|1|a b'
test "$(run_tools game mangohud)" = '||1|mangohud'
test "$(run_tools gamemoderun mangohud --version)" = 'host wrapper: --version'
test "$(ARTITUX_SYSROOT=0 ARTITUX_XCR0=1 sh "$work/check" "$work/tools/mangohud" game)" = 'host wrapper: game'
test "$(ARTITUX_SYSROOT="$work/sysroot" ARTITUX_XCR0=0 sh "$work/check" "$work/tools/mangohud" game)" = 'host wrapper: game'

mkdir "$work/helper" "$work/title"
touch "$work/helper/other.exe" "$work/title/game.EXE"
echo 'Run specifically the included VBS.cmd' > "$work/title/Artifact.DLL"
env -u ARTITUX_XCR0 -u ARTITUX_VBS20 ARTITUX_SYSROOT=0 sh "$work/check" /bin/true "$work/helper/other.exe" "$work/title/game.EXE"
test "$(cat "$work/device")" = 'umip xcr0'
echo legacy > "$work/helper/artifact.dll"
if env -u ARTITUX_XCR0 -u ARTITUX_VBS20 sh "$work/check" /bin/true "$work/helper/other.exe" "$work/title/game.EXE" 2>"$work/conflict"; then exit 1; fi
grep -q 'conflicting game profiles' "$work/conflict"
# Without a sysroot the launcher keeps arming XCR0 itself.
printf 'abi=1 umip=1 xcr0_hook=1 xcr0_native=0\n' > "$work/device"
env -u WINEPREFIX -u ARTITUX_UMIP -u ARTITUX_VBS20 ARTITUX_XCR0=1 ARTITUX_SYSROOT=0 \
    sh "$work/check" /bin/true
test "$(cat "$work/device")" = "umip xcr0"
printf 'abi=1 umip=1 xcr0_hook=1 xcr0_native=0\n' > "$work/device"
check_status ARTITUX_UMIP=0 ARTITUX_XCR0=0
grep -Eq '^  UMIP +FAIL ' "$work/status"
grep -Eq '^  XCR0 +info ' "$work/status"
: > "$work/device"
check_status
grep -Eq '^  UMIP +unknown ' "$work/status"
grep -Eq '^  XCR0 +unknown ' "$work/status"

# A rejected device write is visible, and the requested command still runs.
rm "$work/device"
ln -s /dev/full "$work/device"
env -u WINEPREFIX ARTITUX_UMIP=1 ARTITUX_XCR0=0 sh "$work/check" /bin/true 2>"$work/arm.log"
grep -Fq 'failed to arm' "$work/arm.log"
bash tests/sysroot.sh "$work/.local/bin/artitux"
