#!/usr/bin/env bash
# Exercise the identical-source retry after a busy upgrade without touching DKMS.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work"/{bin,live,src,etc}
cp -r kmod/{modules-load.d,dkms.conf,Makefile,artitux_kmod.h,main.c} "$work/"
sed -e 's/if (( EUID != 0 )); then/if false; then/' \
    -e "s|/run/artitux-kmod-dkms.lock|$work/lock|g" \
    -e "s|/sys/module/artitux_kmod|$work/live|g" \
    -e "s|/etc/modules-load.d|$work/etc|g" \
    -e "s|source_root=/usr/src|source_root=$work/src|" \
    kmod/install-dkms.sh > "$work/install"
cd "$work"
export PATH="$work/bin:$PATH"
PACKAGE_VERSION=$(cut -d'"' -f2 < <(grep "^PACKAGE_VERSION=" dkms.conf))
export PACKAGE_VERSION
src=src/artitux-kmod-$PACKAGE_VERSION
mkdir "$src"
cp main.c Makefile artitux_kmod.h "$src/"
sed -n '/^write_conf() {/,/^}/p' install > conf
source conf
write_conf "$PACKAGE_VERSION" > "$src/dkms.conf"
cat > bin/dkms <<'STUB'
#!/bin/bash
[[ $1 == status ]] || exit 99
echo "artitux-kmod/$PACKAGE_VERSION, $(uname -r), x86_64: installed"
STUB
printf '#!/bin/sh\necho NEW\n' > bin/modinfo
printf '#!/bin/sh\nexit 99\n' > bin/modprobe
chmod +x bin/*
echo OLD > live/srcversion
bash install "$(uname -r)" 2>log
grep -q 'loaded srcversion OLD differs from installed NEW' log
echo NEW > live/srcversion
bash install "$(uname -r)" 2>log
test ! -s log
