#!/usr/bin/env bash
# Run the generated launcher with package extraction and devices stubbed out.
set -euo pipefail
wrapper=$(realpath "${1:?pass the installed launcher}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export ARTITUX_SYSROOT="$work/libraries" PATH="$work/bin:$PATH"
mkdir "$work/bin" "$work/modules" "$work/libraries.build" "$work/libraries.old"
touch "$work/keyring" "$work/libraries.build/keep" "$work/libraries.old/keep"
sed -e "s|/sys/module/|$work/modules/|g" \
    -e "s|/usr/share/pacman/keyrings/archlinux.gpg|$work/keyring|g" "$wrapper" > "$work/run"
for tool in pacman-key ldconfig bsdtar; do ln -s /bin/false "$work/bin/$tool"; done
cat > "$work/bin/unshare" <<'STUB'
#!/bin/sh
set -eu
[ "$1" = -r ] && [ "$3" = -c ] && [ "$5" = sh ] || exit 1
mkdir -p "$6/root/usr/lib" "$6/root/usr/lib32"
echo libc > "$6/root/usr/lib/libc.so.6"
echo libc > "$6/root/usr/lib32/libc.so.6"
STUB
cat > "$work/bin/pacman" <<'STUB'
#!/bin/sh
echo /usr/lib/artitux-test-missing-driver.so
STUB
cat > "$work/bin/mv" <<'STUB'
#!/bin/sh
case "$2" in
    */root) [ -z "${FAIL_MOVE-}" ] || exit 1 ;;
    */previous) [ "${FAIL_MOVE-}" != both ] || exit 1 ;;
esac
exec /bin/mv "$@"
STUB
chmod +x "$work/bin/"{unshare,pacman,mv}
reject() {
    if env "$@" sh "$work/run" --sysroot > "$work/log" 2>&1; then
        echo "unexpected sysroot success" >&2
        exit 1
    fi
    ! grep -q 'sysroot ready' "$work/log" || exit 1
}
mkdir "$work/unrelated"
touch "$work/unrelated/keep"
reject ARTITUX_SYSROOT="$work/unrelated/"
test -f "$work/unrelated/keep"
sh "$work/run" --sysroot >/dev/null
test -s "$ARTITUX_SYSROOT/.artitux-sysroot"
touch "$ARTITUX_SYSROOT/keep"
ln -s "$ARTITUX_SYSROOT" "$work/link"
reject ARTITUX_SYSROOT="$work/link/"
(
    flock -n 8
    reject
    grep -q 'busy' "$work/log"
) 8<"$work"
mkdir "$work/modules/nvidia"
echo test > "$work/modules/nvidia/version"
reject
test -f "$ARTITUX_SYSROOT/keep"
rm "$work/modules/nvidia/version"
reject FAIL_MOVE=publish
test -f "$ARTITUX_SYSROOT/keep"
reject FAIL_MOVE=both
test -f "$work"/.artitux-build.*/previous/keep
grep -q 'previous sysroot preserved' "$work/log"
mv "$work"/.artitux-build.*/previous "$ARTITUX_SYSROOT"
sh "$work/run" --sysroot >/dev/null
test ! -e "$ARTITUX_SYSROOT/keep"
test -f "$work/libraries.build/keep"
test -f "$work/libraries.old/keep"
