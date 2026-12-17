#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C PATH="$PATH:/usr/sbin:/sbin"

if (( EUID != 0 )); then
    echo "install-dkms must be run as root (use sudo)" >&2
    exit 1
fi
cd -- "$(dirname -- "$0")"
kernel=${1:?missing target kernel}
arch=$(uname -m)
name=artitux-kmod
base=$(sed -n 's/^PACKAGE_VERSION="\([^"]*\)"/\1/p' dkms.conf)
[[ $base =~ ^[0-9]+([.][0-9]+)*$ ]] || { echo "Invalid PACKAGE_VERSION in dkms.conf" >&2; exit 1; }

exec 9>/run/artitux-kmod-dkms.lock
flock -x 9
target=(-k "$kernel" -a "$arch")
active_version() {
    dkms status -m "$name" "${target[@]}" |
        sed -nE 's|^artitux-kmod[/,][[:space:]]*([^, ]+),.*: installed([ (].*)?$|\1|p'
}

# Build in a private DKMS tree. Only a completed DKMS build is
# imported into the system tree. Its autoinstall eligibility is published last.
work=$(mktemp -d)
autoload_tmp=
importing=false
switching=false
reload_previous=false
source_root=/usr/src
cleanup() {
    local rc=$? restored=true registered
    trap - EXIT
    set +e
    if (( rc != 0 )) && "$importing"; then
        if "$switching" && [[ -n $previous ]]; then
            echo "Restoring $name/$previous for $kernel" >&2
            dkms install --force -m "$name" -v "$previous" "${target[@]}" || restored=false
            if "$restored" && "$reload_previous"; then modprobe artitux_kmod || restored=false; fi
        fi
        if "$restored"; then
            registered=$(dkms status "${pkg[@]}") || restored=false
            if [[ -n $registered ]]; then
                dkms remove "${pkg[@]}" "${target[@]}" || restored=false
            fi
            if "$restored"; then
                registered=$(dkms status "${pkg[@]}") || restored=false
                if "$restored" && [[ -z $registered ]]; then rm -rf -- "$dest"; fi
            fi
        fi
        if ! "$restored"; then
            echo "DKMS recovery incomplete for $kernel. Check dkms status before rebooting." >&2
        fi
    fi
    [[ -z $autoload_tmp ]] || rm -f -- "$autoload_tmp"
    rm -rf -- "$work"
    exit "$rc"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

write_conf() {
    sed "s/^PACKAGE_VERSION=.*/PACKAGE_VERSION=\"$1\"/" dkms.conf
    cat <<'CONF'
# DKMS autoinstall chooses the highest registration across all kernels.
# Offer this build to new kernels only after a successful explicit install.
if [[ ! -f "$dkms_tree/$PACKAGE_NAME/$PACKAGE_VERSION/source/.artitux-approved" ||
      -L "$dkms_tree/$PACKAGE_NAME/kernel-$kernelver-$arch" ]]; then
    AUTOINSTALL=""
fi
CONF
}

files=(artitux_kmod.h main.c Makefile)
previous=$(active_version)
install -d -m 0755 /etc/modules-load.d
autoload_tmp=$(mktemp /etc/modules-load.d/.artitux.XXXXXX)
install -m 0644 modules-load.d/artitux.conf "$autoload_tmp"

same_sources() {
    [[ $previous == "$base" || $previous == "$base".local[0-9]* ]] || return 1
    local src=$source_root/$name-$previous file
    write_conf "$previous" > "$work/previous.conf" || return 1
    cmp -s "$src/dkms.conf" "$work/previous.conf" || return 1
    for file in "${files[@]}"; do cmp -s "$file" "$src/$file" || return 1; done
}
# Disk state alone cannot establish that a previous busy upgrade took effect.
check_live_module() {
    [[ $kernel == "$(uname -r)" ]] || return 0
    local field disk live
    for field in srcversion version; do
        live=$(cat "/sys/module/artitux_kmod/$field" 2>/dev/null) || live=
        disk=$(modinfo -k "$kernel" -F "$field" artitux_kmod 2>/dev/null) || disk=
        [[ -n $live && -n $disk ]] || continue
        if [[ $live != "$disk" ]]; then
            echo "artitux_kmod: loaded $field $live differs from installed $disk. Reload after tracked games exit or reboot." >&2
        elif [[ $field == version ]]; then
            echo "artitux_kmod: matching version but srcversion unavailable. Reload or reboot after a rebuild." >&2
        fi
        return 0
    done
    echo "artitux_kmod: cannot verify loaded build. Reload or reboot after an upgrade." >&2
}

if same_sources; then
    status=$(dkms status -m "$name" -v "$previous" "${target[@]}")
    if [[ $status != *"Differences between built and installed modules"* &&
          $status != *"Built modules are missing"* ]] &&
       { [[ $kernel != "$(uname -r)" || -d /sys/module/artitux_kmod ]] || modprobe artitux_kmod; }; then
        check_live_module
        touch "$source_root/$name-$previous/.artitux-approved"
        mv -T "$autoload_tmp" /etc/modules-load.d/artitux.conf
        exit 0
    fi
fi

# Never overwrite retained builds or reuse a rejected binary on retry.
version=$base
revision=0
for dir in "$source_root/$name-$base".local*; do
    suffix=${dir##*.local}
    if [[ $suffix =~ ^[1-9][0-9]*$ ]] && (( suffix > revision )); then revision=$suffix; fi
done
if (( revision )) || [[ -e $source_root/$name-$base ]]; then version=$base.local$((revision+1)); fi
dest=$source_root/$name-$version
pkg=(-m "$name" -v "$version")
registered=$(dkms status "${pkg[@]}")
[[ -z $registered && ! -e $dest && ! -L $dest ]] || { echo "DKMS destination already exists for $name/$version" >&2; exit 1; }

src=$work/src/$name-$version
mkdir -p "$src" "$work/tree"
install -m 0644 "${files[@]}" "$src/"
write_conf "$version" > "$src/dkms.conf"
stage=(--dkmstree "$work/tree" --sourcetree "$work/src")
dkms add "${pkg[@]}" "${stage[@]}"
dkms build "${pkg[@]}" "${target[@]}" "${stage[@]}" || {
    rc=$?
    log="$work/tree/$name/$version/build/make.log"
    if [[ -r $log ]]; then cat "$log" >&2; fi
    exit "$rc"
}
dkms mktarball "${pkg[@]}" "${target[@]}" "${stage[@]}" --archive "$work/candidate.tar.gz"

importing=true
dkms ldtarball --sourcetree "$source_root" --archive "$work/candidate.tar.gz"
previous=$(active_version)
flags=()
if [[ -n $previous ]]; then flags+=(--force); fi
switching=true
dkms install "${flags[@]}" "${pkg[@]}" "${target[@]}"

if [[ $kernel == "$(uname -r)" ]]; then
    if [[ ! -d /sys/module/artitux_kmod ]]; then
        modprobe artitux_kmod
    elif modprobe -r artitux_kmod; then
        reload_previous=true
        modprobe artitux_kmod
    else
        echo "Installed $name/$version. Reload after tracked games exit or reboot." >&2
    fi
fi
# If the final config update fails, a retry can finish it using this build.
importing=false
touch "$dest/.artitux-approved"
mv -T "$autoload_tmp" /etc/modules-load.d/artitux.conf
