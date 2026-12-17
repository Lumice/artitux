#!/usr/bin/env bash
set -euo pipefail

# Everything runs inside main so that a download cut off mid-transfer under
# `curl | bash` cannot execute a partial script.
main() {

case "${1-}" in
    "") ;;
    --help|-h)
        cat <<'USAGE'
Usage: install.sh [--global]

Install Artitux for the current user. The optional --global flag also symlinks
the launcher into /usr/local/bin and may ask for a sudo password.
USAGE
        exit 0
        ;;
    --global)
        if [ "$#" -ne 1 ]; then
            echo "install.sh: --global does not accept additional arguments" >&2
            exit 2
        fi
        ;;
    *)
        echo "install.sh: unknown option: $1" >&2
        echo "Usage: install.sh [--global]" >&2
        exit 2
        ;;
esac

REPO="${ARTITUX_REPO:-Lumice/artitux}"
VERSION="${ARTITUX_VERSION:-v1.1.10}"
INSTALL_GLOBAL=0
[ "${1-}" = "--global" ] && INSTALL_GLOBAL=1

LIB_DIR="$HOME/.local/share/artitux"
BIN_DIR="$HOME/.local/bin"
LIB_PATH="$LIB_DIR/Artitux.so"
BIN_PATH="$BIN_DIR/artitux"
GLOBAL_BIN_PATH="/usr/local/bin/artitux"

if [ "$(printf '%s.' "$LIB_PATH" | tr -d ':[:space:]')" != "${LIB_PATH}." ]; then
    echo "install.sh: $LIB_PATH cannot contain ':' or whitespace (it is used in LD_PRELOAD)" >&2
    exit 1
fi

if [ "$VERSION" = "latest" ]; then
    latest_url="$(curl -fsS -o /dev/null -w '%{redirect_url}' "https://github.com/$REPO/releases/latest")"
    case "$latest_url" in
        "https://github.com/$REPO/releases/tag/"*) VERSION="${latest_url##*/}" ;;
        *) VERSION= ;;
    esac
fi
case "$VERSION" in
    ""|*[!A-Za-z0-9._-]*)
        echo "install.sh: could not determine the release to install (got '$VERSION')" >&2
        exit 1
        ;;
esac
asset_url="https://github.com/$REPO/releases/download/$VERSION/Artitux.so"

mkdir -p "$LIB_DIR" "$BIN_DIR"
# Serialize publication, including the compatibility link for direct preloads.
exec 8>"$LIB_DIR/.install.lock"
flock -x 8
tmp_lib="$(mktemp "$LIB_DIR/.Artitux.so.XXXXXX")"
tmp_bin=
link_dir=$(mktemp -d "$LIB_DIR/.link.XXXXXX")
trap 'rm -rf "$link_dir"; rm -f "$tmp_lib" ${tmp_bin:+"$tmp_bin"}' EXIT

echo "artitux: downloading Artitux.so ($VERSION) from $REPO"
curl -fsSL "$asset_url" -o "$tmp_lib"

digest=$(sha256sum < "$tmp_lib")
digest=${digest%% *}
size=$(stat -c %s "$tmp_lib")
case "$VERSION" in
    v1.0.[0-4]|v1.1.[0-6]|v1.1.6-beta1) ;; # Predate release manifests.
    *)
        manifest=$(curl -fsSL "$asset_url.manifest")
        if [ "$manifest" != "$digest $size" ]; then
            echo "install.sh: Artitux.so checksum or size mismatch" >&2
            exit 1
        fi
        ;;
esac

# ELF64, little endian, ET_DYN, x86-64. The loader can ignore a bad
# LD_PRELOAD and still exit successfully, so check the constructor marker.
header=$(od -An -v -tx1 -N20 "$tmp_lib" | tr -d '[:space:]')
case "$header" in
    7f454c46020101??????????????????03003e00) ;;
    *) echo "install.sh: expected an x86-64 ELF shared library" >&2; exit 1 ;;
esac
if ! (ulimit -c 0; env -i LD_PRELOAD="$tmp_lib" /bin/sh -c 'test "${Artitux-}" = 1'); then
    echo "install.sh: cannot load Artitux.so" >&2
    exit 1
fi

tmp_bin="$(mktemp "$BIN_DIR/.artitux.XXXXXX")"
pinned="$LIB_DIR/releases/$digest/Artitux.so"
escaped_lib="$(printf '%s' "$pinned" | sed "s/'/'\\\\''/g")"
{
    cat <<'EOF'
#!/bin/sh
set -eu
set -f

EOF
    printf "lib='%s'\n" "$escaped_lib"
    printf "version='%s'\n" "$VERSION"
    printf "digest='%s'\n" "$digest"
    cat <<'EOF'

# A private sysroot of generic Arch Linux libraries (glibc, Mesa, Vulkan
# loader, and the host NVIDIA driver files). VBS 2.0 needs real XCR0 = 0x7,
# which turns off AVX-512. On hosts whose packages are built for x86-64-v4 or
# znver4 those packages crash then, so the Steam Linux Runtime container
# takes its graphics stack from this sysroot instead (pressure-vessel's
# graphics provider), and Artitux.so arms XCR0 only inside the container.
# ARTITUX_SYSROOT=0 disables it; ARTITUX_SYSROOT=PATH selects another one.
lib_dir=${lib%/releases/*/Artitux.so}
sysroot=${ARTITUX_SYSROOT:-$lib_dir/sysroot}
sysroot_ready() {
    [ "${ARTITUX_SYSROOT-}" != 0 ] && [ -f "$sysroot/.artitux-sysroot" ] &&
    [ -s "$sysroot/usr/lib/libc.so.6" ] && [ -s "$sysroot/usr/lib32/libc.so.6" ]
}
# Prints the NVIDIA driver version the sysroot was built for when the loaded
# kernel driver differs; the copied user-space files must match it.
sysroot_stale_nvidia() {
    loaded=$(cat /sys/module/nvidia/version 2>/dev/null) || return 0
    built=$(sed -n 's/^nvidia=//p' "$sysroot/.artitux-sysroot" 2>/dev/null) || built=
    if [ "$loaded" != "$built" ]; then
        echo "${built:-none} (loaded: $loaded)"
    fi
}

check_sysroot_target() {
    if [ ! -L "$sysroot" ]; then
        [ -e "$sysroot" ] || return 0
        marker="$sysroot/.artitux-sysroot"
        if [ -d "$sysroot" ] && [ -f "$marker" ] && [ ! -L "$marker" ] &&
           grep -q '^built=.' "$marker"; then
            return 0
        fi
    fi
    echo "artitux: refusing to replace an unmanaged sysroot: $sysroot" >&2
    return 1
}

cleanup_sysroot() {
    if [ -d "$work/previous" ] && [ "$published" = 0 ]; then
        if [ -e "$sysroot" ] || [ -L "$sysroot" ] || ! mv -T "$work/previous" "$sysroot"; then
            echo "artitux: previous sysroot preserved at $work/previous" >&2
            return 1
        fi
    fi
    rm -rf -- "$work"
}

# Both architectures need their own layer manifest and shared library.
mangohud_ready() {
    [ -s "$1/usr/share/vulkan/implicit_layer.d/MangoHud.x86_64.json" ] &&
    [ -s "$1/usr/share/vulkan/implicit_layer.d/MangoHud.x86.json" ] &&
    [ -s "$1/usr/lib/mangohud/libMangoHud.so" ] &&
    [ -s "$1/usr/lib32/mangohud/libMangoHud.so" ]
}

build_sysroot() {
    for tool in pacman pacman-key unshare ldconfig bsdtar flock; do
        if ! command -v "$tool" >/dev/null 2>&1; then
            echo "artitux: --sysroot needs $tool (Arch Linux or CachyOS)" >&2
            return 1
        fi
    done
    if [ ! -r /usr/share/pacman/keyrings/archlinux.gpg ]; then
        echo "artitux: --sysroot needs the archlinux-keyring package" >&2
        return 1
    fi
    case "$sysroot" in
        /*) ;;
        *) echo "artitux: ARTITUX_SYSROOT must be an absolute path" >&2; return 1 ;;
    esac
    while [ "${sysroot%/}" != "$sysroot" ]; do sysroot=${sysroot%/}; done
    case "${sysroot##*/}" in
        ""|.|..) echo "artitux: invalid sysroot directory" >&2; return 1 ;;
    esac
    parent=${sysroot%/*}/
    mkdir -p "$parent"
    exec 9<"$parent"
    flock -n 9 || { echo "artitux: sysroot directory is busy" >&2; return 1; }
    check_sysroot_target
    mirror=${ARTITUX_SYSROOT_MIRROR:-https://geo.mirror.pkgbuild.com}
    work=$(mktemp -d "$parent.artitux-build.XXXXXXXX")
    published=0
    trap cleanup_sysroot EXIT
    trap 'exit 1' HUP INT TERM
    mkdir -p "$work/db" "$work/cache" "$work/gnupg" "$work/root"
    {
        printf '[options]\nArchitecture = x86_64\nSigLevel = Required DatabaseOptional\nDisableSandbox\n'
        for repo in core extra multilib; do
            printf '[%s]\nServer = %s/$repo/os/$arch\n' "$repo" "$mirror"
        done
    } >"$work/pacman.conf"
    packages="glibc gcc-libs libglvnd mesa vulkan-icd-loader vulkan-radeon vulkan-intel vulkan-swrast"
    packages="$packages lib32-glibc lib32-gcc-libs lib32-libglvnd lib32-mesa lib32-vulkan-icd-loader"
    packages="$packages lib32-vulkan-radeon lib32-vulkan-intel lib32-vulkan-swrast"
    extras=${ARTITUX_SYSROOT_PACKAGES-}
    if [ -z "${ARTITUX_SYSROOT_PACKAGES+x}" ] && [ -f "$sysroot/.artitux-sysroot" ]; then
        extras=$(sed -n 's/^extras=//p' "$sysroot/.artitux-sysroot")
    fi
    for item in $extras; do
        case "$item" in
            mangohud|lib32-mangohud) extras="$extras mangohud lib32-mangohud"; break ;;
        esac
    done
    selected=
    hud=0
    # Accept plain Arch package names only. Globbing is off in this launcher.
    for package in $extras; do
        case "$package" in
            [-.]*|*[!a-z0-9@._+-]*)
                echo "artitux: invalid sysroot package name: $package" >&2
                return 1 ;;
        esac
        case " $packages " in *" $package "*) continue ;; esac
        if [ "$package" = mangohud ]; then hud=1; fi
        selected="${selected:+$selected }$package"
        packages="$packages $package"
    done
    echo "artitux: downloading generic Arch packages into $work"
    # As root in a user namespace: pacman verifies every package signature
    # against archlinux-keyring, and bsdtar unpacks without owner changes.
    # shellcheck disable=SC2086
    if ! unshare -r sh -c '
        set -e
        work=$1
        shift
        pacman-key --gpgdir "$work/gnupg" --init >/dev/null 2>&1
        pacman-key --gpgdir "$work/gnupg" --populate archlinux >/dev/null 2>&1
        pacman --config "$work/pacman.conf" --dbpath "$work/db" \
            --gpgdir "$work/gnupg" --cachedir "$work/cache" --logfile /dev/null \
            --noconfirm --noprogressbar -Syw "$@" >"$work/pacman.log" 2>&1
        gpgconf --homedir "$work/gnupg" --kill all >/dev/null 2>&1 || :
        for package in "$work"/cache/*.pkg.tar.zst; do
            bsdtar -xf "$package" -C "$work/root" --no-same-owner \
                --exclude .PKGINFO --exclude .BUILDINFO --exclude .MTREE \
                --exclude .INSTALL --exclude .CHANGELOG
        done
        ldconfig -r "$work/root"
    ' sh "$work" $packages 9<&-; then
        echo "artitux: building the sysroot failed" >&2
        if [ -f "$work/pacman.log" ]; then tail -n 30 "$work/pacman.log" >&2; fi
        return 1
    fi
    for file in usr/lib/libc.so.6 usr/lib32/libc.so.6; do
        if [ ! -s "$work/root/$file" ]; then
            echo "artitux: incomplete sysroot, missing $file" >&2
            return 1
        fi
    done

    if [ "$hud" = 1 ] && ! mangohud_ready "$work/root"; then
        echo "artitux: incomplete sysroot, missing MangoHud Vulkan libraries or manifests" >&2
        return 1
    fi

    # NVIDIA's user-space driver must match the loaded kernel module, so copy
    # the host's files (NVIDIA's own binaries, not built for x86-64-v4).
    nvidia=
    if [ -r /sys/module/nvidia/version ]; then
        nvidia=$(cat /sys/module/nvidia/version)
        if ! files=$(pacman -Qlq nvidia-utils lib32-nvidia-utils) || [ -z "$files" ]; then
            echo "artitux: need both nvidia-utils and lib32-nvidia-utils for this sysroot" >&2
            return 1
        fi
        old_ifs=$IFS
        IFS='
'
        for file in $files; do
            case "$file" in
                /usr/lib/*|/usr/lib32/*|/usr/share/vulkan/*|/usr/share/glvnd/*|/usr/share/egl/*) ;;
                *) continue ;;
            esac
            case "$file" in
                */) mkdir -p "$work/root$file" ;;
                *) cp -P "$file" "$work/root$file" ;;
            esac
        done
        IFS=$old_ifs
        for arch in lib lib32; do
            if [ ! -s "$work/root/usr/$arch/libGLX_nvidia.so.$nvidia" ]; then
                echo "artitux: $arch NVIDIA libraries do not match loaded driver $nvidia. Check packages and reboot after a driver update." >&2
                return 1
            fi
        done
    fi
    built=$(date -u +%Y-%m-%dT%H:%M:%SZ)
    {
        echo "built=$built"
        echo "mirror=$mirror"
        echo "packages=$packages"
        echo "extras=$selected"
        echo "nvidia=$nvidia"
    } >"$work/root/.artitux-sysroot"
    check_sysroot_target
    if [ -d "$sysroot" ]; then mv -T "$sysroot" "$work/previous"; fi
    mv -T "$work/root" "$sysroot"
    sysroot_ready || { echo "artitux: sysroot publication failed" >&2; return 1; }
    published=1
    echo "artitux: sysroot ready: $sysroot ($(du -sh "$sysroot" | cut -f1))"
}

check() {
    failed=0
    flags="$(grep -m1 '^flags' /proc/cpuinfo 2>/dev/null || true)"
    if [ -n "$flags" ]; then flags=" ${flags#*:} "; fi
    report() {
        printf '  %-12s %-5s %s\n' "$1" "$2" "$3"
        if [ "$2" = FAIL ]; then failed=1; fi
    }
    has_flag() {
        case "$flags" in *" $1 "*) return 0 ;; esac
        return 1
    }

    kmod_status=""
    if [ -d /sys/module/artitux_kmod ]; then
        kmod_status=$(cat /dev/artitux 2>/dev/null) || kmod_status=""
    fi
    kmod_has() {
        case " $kmod_status " in *" $1 "*) return 0 ;; esac
        return 1
    }

    echo "artitux $version"
    library_ok=0
    if [ ! -f "$lib" ] || [ ! -r "$lib" ]; then
        report library FAIL "not found: $lib (reinstall with install.sh)"
    elif ! actual=$(sha256sum < "$lib") || [ "${actual%% *}" != "$digest" ]; then
        report library FAIL "checksum mismatch: $lib (reinstall with install.sh)"
    elif ! (ulimit -c 0; env -i LD_PRELOAD="$lib" /bin/sh -c 'test "${Artitux-}" = 1'); then
        report library FAIL "cannot load $lib"
    else
        library_ok=1
        report library ok "$lib"
    fi

    if [ -z "$flags" ]; then
        report UMIP unknown "cannot read the CPU flags from /proc/cpuinfo"
    elif ! has_flag umip; then
        report UMIP ok "disabled"
    elif [ -d /sys/module/umip_patch ]; then
        report UMIP ok "enabled, but the umip_patch module is loaded"
    elif kmod_has umip=1 && [ "$(cat /sys/module/artitux_kmod/parameters/umip_global 2>/dev/null)" = Y ]; then
        report UMIP ok "handled globally by artitux_kmod"
    elif [ "${ARTITUX_UMIP-1}" != 0 ] && [ -w /dev/artitux ] && kmod_has umip=1; then
        report UMIP ok "enabled, handled per-process by artitux_kmod"
    elif [ "${ARTITUX_UMIP-1}" != 0 ] && [ -d /sys/module/artitux_kmod ] && ! kmod_has umip=0 && ! kmod_has umip=1; then
        report UMIP unknown "could not read UMIP capability from /dev/artitux"
    else
        report UMIP FAIL "enabled (see \"Requirements\" in the README)"
    fi

    if [ -z "$flags" ]; then
        report CPUID unknown "cannot read the CPU flags from /proc/cpuinfo"
    elif has_flag cpuid_fault; then
        report CPUID ok "CPUID faulting is supported"
    elif [ -d /sys/module/cpuid_fault_emulation ]; then
        report CPUID ok "CPUID faulting comes from the cpuid_fault_emulation module"
    else
        report CPUID FAIL "CPUID faulting is not available (see \"Requirements\" in the README)"
    fi

    # VBS 2.0 needs XCR0 = 0x7 (x87, SSE, AVX). XGETBV is not available from
    # the shell, but clearcpuid also removes the matching flags, so the flags
    # show which state components the kernel enabled. Only VBS 2.0 needs this,
    # so it is never a failure.
    # Per-process XCR0 = 0x7 also applies to the programs Steam and umu run
    # before Wine (bash, python3). On a system built for x86-64-v4 or znver4
    # they use AVX-512 and die with SIGILL. Arm a throwaway child the way the
    # launcher does and run them. Prints the program that crashed, "unknown"
    # with a reason if a probe failed, or nothing if both passed.
    xcr0_probe() {
        failure=
        for probe in bash python3; do
            if ! command -v "$probe" >/dev/null 2>&1; then
                failure="missing $probe"
                continue
            fi
            case "$probe" in
                bash) set -- bash -c '/bin/true && /bin/true' ;;
                python3) set -- python3 -c 'import json, subprocess' ;;
            esac
            probe_preload=
            if [ "$library_ok" = 1 ]; then probe_preload=$lib; fi
            probe_status=0
            (
                unset WINEPREFIX ARTITUX_XCR0_LATE
                LD_PRELOAD="$probe_preload" sh -c '
                    ulimit -c 0 2>/dev/null || :
                    [ -n "$LD_PRELOAD" ] || unset LD_PRELOAD
                    echo xcr0 >/dev/artitux 2>/dev/null || exit 125
                    exec "$@"
                ' sh "$@" </dev/null >/dev/null 2>&1
                exit $?
            ) 2>/dev/null || probe_status=$?
            case "$probe_status" in
                0) ;;
                125) echo "unknown:could not arm a test process through /dev/artitux"; return 0 ;;
                132) echo "$probe"; return 0 ;; # 128 + SIGILL
                *) failure="$probe exited with status $probe_status" ;;
            esac
        done
        if [ -n "$failure" ]; then echo "unknown:$failure"; fi
    }

    if [ -z "$flags" ]; then
        report XCR0 unknown "cannot read the CPU flags from /proc/cpuinfo"
    elif ! has_flag avx; then
        report XCR0 info "no AVX, so VBS 2.0 cannot run on this CPU"
    else
        extra=""
        if has_flag avx512f; then extra="avx512f"; fi
        if has_flag ospke; then extra="${extra:+$extra,}pku"; fi
        if has_flag amx_tile; then extra="${extra:+$extra,}amx_tile"; fi
        if kmod_has xcr0_native=1; then
            report XCR0 ok "0x7, ready for VBS 2.0"
        elif [ -d /sys/module/artitux_kmod ]; then
            if ! kmod_has xcr0_native=0; then
                report XCR0 unknown "could not read XCR0 capability from /dev/artitux"
            elif [ "${ARTITUX_XCR0:-${ARTITUX_VBS20:-1}}" = 0 ]; then
                report XCR0 info "host XCR0 differs from 0x7; per-process arming is disabled"
            elif kmod_has xcr0_hook=1 && [ -w /dev/artitux ]; then
                params=/sys/module/artitux_kmod/parameters
                read_counter() {
                    if [ -r "$params/$1" ]; then cat "$params/$1" 2>/dev/null || echo unreadable
                    else echo absent; fi
                }
                returns_before=$(read_counter unhandled_returns)
                missed_before=$(read_counter switch_fpu_missed)
                crashed=$(xcr0_probe)
                for counter in unhandled_returns switch_fpu_missed; do
                    before=$returns_before
                    if [ "$counter" = switch_fpu_missed ]; then before=$missed_before; fi
                    count=$(read_counter "$counter")
                    case "$count" in
                        absent) [ "$before" != absent ] || continue ;;
                        0) [ "$before" != 0 ] || continue ;;
                        ''|*[!0-9]*) ;;
                        *) if [ "$before" = "$count" ]; then
                               report history info "$counter=$count before probe, unchanged"
                               continue
                           fi ;;
                    esac
                    report kernel unknown "$counter changed or unreadable ($before to $count)"
                    if [ -z "$crashed" ]; then crashed="unknown:cannot confirm XCR0 ($counter)"; fi
                done
                stale=
                if sysroot_ready; then stale=$(sysroot_stale_nvidia); fi
                if [ -n "$stale" ]; then
                    report sysroot FAIL "built for NVIDIA $stale; run 'artitux --sysroot' again"
                elif [ "$sysroot" != 0 ] && [ -f "$sysroot/.artitux-sysroot" ] && ! sysroot_ready; then
                    report sysroot FAIL "missing libc files; run 'artitux --sysroot' again"
                fi
                case "$crashed" in
                    "") report XCR0 ok "0x7 available per-process for VBS 2.0 via artitux_kmod" ;;
                    unknown:*) report XCR0 unknown "${crashed#unknown:}" ;;
                    *)
                        if ! sysroot_ready; then
                            report XCR0 info "$crashed crashes (SIGILL) with XCR0 = 0x7; system packages need AVX-512 (x86-64-v4 or znver4). Run 'artitux --sysroot' for VBS 2.0 (see docs/vbs-2.0.md)"
                        elif [ -n "$stale" ]; then
                            report XCR0 info "sysroot was built for NVIDIA $stale; run 'artitux --sysroot' again"
                        else
                            report XCR0 ok "0x7 per-process for VBS 2.0, with generic libraries from $sysroot"
                        fi
                        ;;
                esac
            elif kmod_has xcr0_hook=0 || [ ! -w /dev/artitux ]; then
                report XCR0 info "per-process XCR0 is unavailable (see docs/vbs-2.0.md)"
            else
                report XCR0 unknown "could not read XCR0 hook capability from /dev/artitux"
            fi
        elif [ -z "$extra" ]; then
            report XCR0 ok "CPU flags indicate 0x7, ready for VBS 2.0"
        else
            report XCR0 info "not 0x7; VBS 2.0 needs clearcpuid=$extra (see docs/vbs-2.0.md)"
        fi
    fi

    # Artifact games need the kernel to allow FSGSBASE in user space
    # (AT_HWCAP2 bit 1), the same test the library makes.
    hwcap2="$(LD_SHOW_AUXV=1 /bin/true 2>/dev/null | sed -n 's/^AT_HWCAP2: *//p')"
    case "$hwcap2" in
        0x*[!0-9a-fA-F]*|"") report FSGSBASE unknown "cannot read AT_HWCAP2" ;;
        0x*)
            if [ $((hwcap2 & 2)) -ne 0 ]; then
                report FSGSBASE ok "enabled for user space"
            else
                report FSGSBASE FAIL "not enabled for user space (check for nofsgsbase on the kernel command line)"
            fi
            ;;
        *) report FSGSBASE unknown "cannot read AT_HWCAP2" ;;
    esac

    # Count the CPUs this process may run on, as the library does.
    cpus=unknown
    allowed="$(sed -n 's/^Cpus_allowed_list:[[:space:]]*//p' /proc/self/status 2>/dev/null || true)"
    if [ -n "$allowed" ]; then
        cpus=0
        old_ifs=$IFS
        IFS=,
        for range in $allowed; do
            case "$range" in
                *-*) cpus=$((cpus + ${range#*-} - ${range%-*} + 1)) ;;
                *) cpus=$((cpus + 1)) ;;
            esac
        done
        IFS=$old_ifs
    fi
    if [ -n "${WINE_CPU_TOPOLOGY-}" ]; then
        report CPUs info "$cpus available; WINE_CPU_TOPOLOGY is set, so Artitux uses that value"
    elif [ "${ARTITUX_CPU_CAP-}" = 0 ]; then
        report CPUs info "$cpus available; ARTITUX_CPU_CAP=0, so Wine sees all of them"
    elif [ "$cpus" != unknown ] && [ "$cpus" -gt 16 ]; then
        report CPUs info "$cpus available; Artitux limits Wine to the first 16"
    elif [ "$cpus" != unknown ] && [ "$cpus" -gt 0 ] && [ "$cpus" -lt 16 ]; then
        report CPUs info "$cpus available; Artitux shows Wine 16 CPUs by repeating them"
    else
        report CPUs ok "$cpus available"
    fi

    return "$failed"
}

case "${1-}" in
    --version|--check|--sysroot)
        if [ "$#" -ne 1 ]; then
            echo "artitux: $1 does not accept additional arguments" >&2
            exit 2
        fi
        if [ "$1" = --version ]; then
            echo "artitux $version"
            echo "library: $lib"
            exit 0
        fi
        if [ "$1" = --sysroot ]; then
            # A conditional call would suppress errexit inside the builder.
            build_sysroot
            exit 0
        fi
        check && exit 0
        exit 1
        ;;
esac

if [ ! -r "$lib" ]; then
    echo "artitux: library not found: $lib" >&2
    echo "  Reinstall with install.sh" >&2
    exit 1
fi

case "$lib" in
    *:*)
        echo "artitux: library path cannot contain ':' or whitespace when used in LD_PRELOAD" >&2
        exit 1
        ;;
esac
if [ "$(printf '%s.' "$lib" | tr -d '[:space:]')" != "${lib}." ]; then
    echo "artitux: library path cannot contain ':' or whitespace when used in LD_PRELOAD" >&2
    exit 1
fi

if [ "$#" -eq 0 ]; then
    echo "artitux: no command given -- use it as a launch option:" >&2
    echo "  $0 %command%" >&2
    exit 1
fi

preload="${LD_PRELOAD-}"
command_name="${1##*/}"
filtered=
old_ifs=$IFS
IFS=":$old_ifs"
for entry in $preload; do
    [ -n "$entry" ] || continue
    case "$entry" in
        "$lib"|"$lib_dir/Artitux.so"|"$lib_dir"/releases/*/Artitux.so) continue ;;
    esac
    if [ "$command_name" = gamescope ]; then
        case "${entry##*/}" in
            gameoverlayrenderer.so) continue ;;
        esac
    fi
    filtered="${filtered:+$filtered:}$entry"
done
IFS=$old_ifs

# Steam emulators shipped with a release (gbe_fork, Goldberg) can take the
# app ID from the IDs Steam sets for a non-Steam shortcut. Give them the ID
# from the release's own steam_settings/steam_appid.txt instead.
# ARTITUX_STEAM_IDS=0 turns this off.
steam_ids() {
    if [ "${ARTITUX_STEAM_IDS-1}" = 0 ]; then
        return 0
    fi
    for arg in "$@"; do
        case "$arg" in
            *.[eE][xX][eE]) ;;
            *) continue ;;
        esac
        if [ ! -f "$arg" ]; then
            continue
        fi
        case "$arg" in
            */*) dir=${arg%/*} ;;
            *) dir=. ;;
        esac
        file="$dir/steam_settings/steam_appid.txt"
        if [ ! -r "$file" ]; then
            continue
        fi
        appid=$(tr -d '[:space:]' <"$file" 2>/dev/null || true)
        case "$appid" in
            '' | *[!0-9]*) return 0 ;;
        esac
        if [ "${#appid}" -gt 10 ]; then
            return 0
        fi
        export SteamAppId="$appid" SteamGameId="$appid" SteamOverlayGameId="$appid"
        if [ "${ARTITUX_DEBUG-}" = 1 ]; then
            echo "artitux: Steam app ID $appid from $file" >&2
        fi
        return 0
    done
}
steam_ids "$@"

# If artitux_kmod is loaded (/dev/artitux), arm per-process policies on this
# shell PID right before exec so they survive fork, threads, exec, and
# pressure-vessel containers. UMIP is armed by default; XCR0 = 0x7 is armed
# only for VBS 2.0 releases (or when forced via ARTITUX_XCR0 / ARTITUX_VBS20).
arm_kmod() {
    if [ ! -w /dev/artitux ]; then
        return 0
    fi
    want_umip=1
    want_xcr0=0
    if [ "${ARTITUX_UMIP-1}" = 0 ]; then
        want_umip=0
    fi
    case "${ARTITUX_XCR0-}" in
        1) want_xcr0=1 ;;
        0) want_xcr0=0 ;;
        "")
            case "${ARTITUX_VBS20-}" in
                1) want_xcr0=1 ;;
                0) want_xcr0=0 ;;
                "")
                    detected_mode=
                    for arg in "$@"; do
                        case "$arg" in
                            *.[eE][xX][eE]) ;;
                            *) continue ;;
                        esac
                        [ -f "$arg" ] || continue
                        case "$arg" in
                            */*) dir=${arg%/*} ;;
                            *) dir=. ;;
                        esac
                        # Look beside the executable first. Expand deeper
                        # layouts only when the sibling lookup failed.
                        found_dll=
                        dll='[aA][rR][tT][iI][fF][aA][cC][tT].[dD][lL][lL]'
                        set +f
                        for cand in "$dir"/$dll; do
                            if [ -f "$cand" ] && [ -r "$cand" ]; then found_dll=$cand; break; fi
                        done
                        if [ -z "$found_dll" ]; then
                            for cand in "$dir"/../$dll "$dir"/../../$dll \
                                "$dir"/../platform/*/$dll "$dir"/*/$dll \
                                "$dir"/*/*/$dll "$dir"/*/*/*/$dll; do
                                if [ -f "$cand" ] && [ -r "$cand" ]; then found_dll=$cand; break; fi
                            done
                        fi
                        set -f
                        if [ -n "$found_dll" ]; then
                            mode=0
                            if LC_ALL=C grep -Fqa "Run specifically the included VBS.cmd" "$found_dll" 2>/dev/null; then mode=1; fi
                            if [ -n "${detected_mode-}" ] && [ "$detected_mode" != "$mode" ]; then
                                echo "artitux: conflicting game profiles; set ARTITUX_XCR0=0 or 1 explicitly" >&2
                                exit 1
                            fi
                            detected_mode=$mode
                            want_xcr0=$mode
                        fi
                    done
                    ;;
            esac
            ;;
    esac

    # With a sysroot, leave XCR0 alone here: host programs (Steam's scripts,
    # umu, pressure-vessel) may be built for AVX-512. The container takes
    # its libraries from the sysroot and Artitux.so arms XCR0 there.
    if [ "$want_xcr0" = 1 ] && [ "$sysroot" != 0 ] && [ -f "$sysroot/.artitux-sysroot" ] && ! sysroot_ready; then
        echo "artitux: incomplete sysroot; run artitux --sysroot again" >&2
        exit 1
    fi
    if [ "$want_xcr0" = 1 ] && sysroot_ready; then
        want_xcr0=0
        using_sysroot=1
        export PRESSURE_VESSEL_GRAPHICS_PROVIDER="$sysroot" ARTITUX_XCR0_LATE=1
        stale=$(sysroot_stale_nvidia)
        if [ -n "$stale" ]; then
            echo "artitux: sysroot was built for NVIDIA $stale; run 'artitux --sysroot' again" >&2
            exit 1
        fi
        # Host libraries preloaded by path (gamemode, MangoHud) would run
        # under XCR0 = 0x7 in the container.
        kept=
        old_ifs=$IFS
        IFS=:
        for entry in $filtered; do
            case "$entry" in
                /usr/*|/lib/*|/lib32/*|/lib64/*|libMangoHud_shim.so|libMangoHud_opengl.so|libMangoHud_dlsym.so|libMangoHud.so|libgamemodeauto.so|libgamemodeauto.so.0)
                    if [ "${ARTITUX_DEBUG-}" = 1 ]; then
                        echo "artitux: dropping host preload $entry for the sysroot" >&2
                    fi
                    continue
                    ;;
            esac
            kept="${kept:+$kept:}$entry"
        done
        IFS=$old_ifs
        filtered=$kept
        if [ "${ARTITUX_DEBUG-}" = 1 ]; then
            echo "artitux: VBS 2.0 with sysroot $sysroot; XCR0 is armed in the container" >&2
        fi
    fi

    req=""
    if [ "$want_umip" = 1 ]; then req="umip"; fi
    if [ "$want_xcr0" = 1 ]; then req="${req:+$req }xcr0"; fi
    if [ -n "$req" ]; then
        if echo "$req" >/dev/artitux 2>/dev/null; then
            if [ "${ARTITUX_DEBUG-}" = 1 ]; then
                echo "artitux: armed /dev/artitux ($req)" >&2
            fi
        else
            echo "artitux: failed to arm /dev/artitux ($req); continuing launch" >&2
        fi
    fi
}
using_sysroot=0
arm_kmod "$@"

# Faugus puts [gamemoderun] mangohud after Artitux. Running the host
# MangoHud wrapper here would add its OpenGL shim after preload filtering.
# Use the provider's Vulkan layer and keep the original argument boundaries.
if [ "$using_sysroot" = 1 ]; then
    gamemode_command=
    if [ "${1##*/}" = gamemoderun ] && [ "$#" -gt 1 ] && [ "${2##*/}" = mangohud ]; then
        gamemode_command=$1
        shift
    fi
    if [ "${1##*/}" = mangohud ] && [ "$#" -gt 1 ] && [ "$2" != --version ] && [ "$2" != --help ]; then
        shift
        if [ "$1" = --dlsym ] && [ "$#" -gt 1 ]; then shift; fi
        if [ "$1" = -- ] && [ "$#" -gt 1 ]; then shift; fi
        export MANGOHUD=1
    fi
    if [ -n "$gamemode_command" ]; then set -- "$gamemode_command" "$@"; fi
    if [ "${MANGOHUD-}" = 1 ] && ! mangohud_ready "$sysroot"; then
        echo "artitux: run ARTITUX_SYSROOT_PACKAGES=mangohud artitux --sysroot to add the MangoHud Vulkan layer" >&2
    fi
fi

export LD_PRELOAD="$lib${filtered:+:$filtered}"
if [ "$using_sysroot" = 1 ] && [ "${1##*/}" = gamemoderun ] && [ "$#" -gt 1 ]; then
    # Register this PID on the host. env then execs the actual command
    # with the filtered list, keeping the host GameMode client out of Wine.
    wrapper=$1
    shift
    exec "$wrapper" /usr/bin/env "LD_PRELOAD=$LD_PRELOAD" "$@"
fi
exec "$@"
EOF
} >"$tmp_bin"
chmod 0755 "$tmp_bin"

# Each temporary file is on the destination filesystem.
chmod 0644 "$tmp_lib"
# The launcher points to one complete generation for its entire lifetime.
# Publish it before changing the old path used by pre-1.1.10 launchers.
mkdir -p "${pinned%/*}"
mv -fT "$tmp_lib" "$pinned"
ln -s "releases/$digest/Artitux.so" "$link_dir/Artitux.so"
mv -fT "$tmp_bin" "$BIN_PATH"
tmp_bin=
mv -fT "$link_dir/Artitux.so" "$LIB_PATH"

if [ "$INSTALL_GLOBAL" -eq 1 ]; then
    if ! command -v sudo >/dev/null 2>&1; then
        echo "install.sh: --global requires sudo" >&2
        exit 1
    fi
    echo "artitux: installing global launcher to $GLOBAL_BIN_PATH"
    sudo ln -sf "$BIN_PATH" "$GLOBAL_BIN_PATH"
fi

echo "artitux: installed library to $LIB_PATH"
echo "artitux: installed launcher to $BIN_PATH"

if [ "$INSTALL_GLOBAL" -eq 1 ]; then
    echo "artitux: global launcher installed to $GLOBAL_BIN_PATH"
fi

echo
echo "To check your system, run:"
echo "  $BIN_PATH --check"

echo
echo "Set your game's launch command to:"
echo "  $BIN_PATH %command%"

if [ "$INSTALL_GLOBAL" -eq 1 ]; then
    echo
    echo "Bare 'artitux' now resolves through $GLOBAL_BIN_PATH."
else
    echo
    echo "GUI launchers may not inherit $BIN_DIR in PATH. Use the absolute path above"
    echo "for Steam, Faugus, Lutris, and other desktop launchers."
    echo "To make bare 'artitux' available, rerun this installer with --global."
fi

echo
echo "In a launcher that only accepts environment variables, set:"
echo "  LD_PRELOAD=$LIB_PATH"
echo "Keep any existing LD_PRELOAD value and prepend Artitux with a colon."

}

main "$@"
