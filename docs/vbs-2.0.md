# VBS 2.0

> [!NOTE]
> Rayman Origins Enhanced Edition is a VBS 2.0 release and needs this setup.
> For VBS 1.9 games you can skip this page and do not need `artitux_kmod`
> unless you want per-process UMIP handling.

## How Artitux selects the mode

Artitux recognizes VBS 2.0 releases by itself: their `artifact.dll` contains
the check that asks you to run `VBS.cmd`. Other releases use VBS 1.9 mode.

A VBS 2.0 release only starts when `XCR0` is `0x7`. Otherwise it shows a
dialog that says to run `VBS.cmd`.

To choose the mode yourself, set `ARTITUX_VBS20=1` (VBS 2.0) or
`ARTITUX_VBS20=0` (VBS 1.9) for the game. For Steam:

```text
ARTITUX_VBS20=1 /home/USERNAME/.local/bin/artitux %command%
```

VBS 2.0 mode already reports AVX support. It does not need `PROTON_AVX=1`.

## Option 1: Keep AVX-512 with `artitux_kmod` (recommended)

Artitux includes a DKMS kernel module in [kmod/](../kmod/README.md) that sets
`XCR0 = 0x7` only for VBS 2.0 games and handles UMIP (`SGDT`/`SIDT`). VBS 1.9
games and the rest of the system keep full AVX-512 and PKU. It can be unloaded
normally with `modprobe -r artitux_kmod` when no tracked games are running.

1. Install your kernel headers and DKMS (and QEMU/KVM if you want to run the
   optional VM check), then clone this repository:

   ```sh
   git clone https://github.com/Lumice/artitux.git
   cd artitux
   ```

2. Optional: test the module in a disposable QEMU/KVM guest against your
   installed kernel:

   ```sh
   make -C kmod vm-test
   ```

3. Install (or upgrade) via DKMS and enable loading at boot (signs
   automatically if DKMS MOK signing is configured for Secure Boot):

   ```sh
   sudo make -C kmod install-dkms
   ```

   To remove the module later:

   ```sh
   sudo make -C kmod uninstall-dkms
   ```

4. If you installed Artitux before `v1.1.1`, re-run `install.sh` so your
   `artitux` launcher knows how to arm `/dev/artitux`. Then check readiness:

   ```sh
   ~/.local/bin/artitux --check
   ```

   Both `UMIP` and `XCR0` should report `ok` via `artitux_kmod`.

5. Launch games in Steam normally with no extra wrapper:

   ```text
   /home/USERNAME/.local/bin/artitux %command%
   ```

   `artitux` arms UMIP automatically and only arms `XCR0 = 0x7` when the game
   is a VBS 2.0 release (or when `ARTITUX_XCR0=1` / `ARTITUX_VBS20=1` is set).

### Systems built for AVX-512 (CachyOS `znver4` and `v4`)

Some distributions build their packages for x86-64-v4 or znver4, for example
the CachyOS `znver4` and `v4` repositories. Those packages use AVX-512, so they
crash (`SIGILL`) when `XCR0` is `0x7`. Without the step below, a VBS 2.0 game
can fail before Wine starts. The `XCR0` line in `artitux --check` tests host
programs without changing your Wine prefix. If the result is `unknown`, check
that both `bash` and `python3` are available and run the check again. The test
does not run Proton inside the container. Enable `ARTITUX_DEBUG=1` to see
errors from the deferred XCR0 request during launch.

On Arch Linux and CachyOS, build a private set of generic Arch Linux libraries
once:

```sh
~/.local/bin/artitux --sysroot
```

It downloads generic Arch packages for glibc, Mesa and Vulkan,
including 32-bit libraries and their dependencies. It checks package
signatures with `archlinux-keyring` and stores
them in `~/.local/share/artitux/sysroot`. It needs no root rights. With an
NVIDIA GPU it also copies your installed NVIDIA driver files, so run it again
after every NVIDIA driver update. `artitux --check` and the launcher remind you.

To choose a different location, set `ARTITUX_SYSROOT` to a new absolute
directory path. Rebuilds require an existing Artitux marker and use
`flock` to prevent simultaneous updates. If replacement fails, Artitux
restores the previous copy or prints where it was saved.

For a VBS 2.0 game, Artitux then gives this library set to the Steam Linux
Runtime container (Steam and umu-based launchers such as Faugus, Lutris and
Heroic). Artitux defers the change through the umu launcher script and
Proton so Python and the Steam Runtime launcher service keep their normal
CPU features on supported launch paths. Wine and the game run with
`XCR0 = 0x7`. Set `ARTITUX_DEBUG=1` to log the XCR0 values at startup.

- Select a Proton built for generic x86-64, such as Valve's Proton or
  GE-Proton, not a build for x86-64-v4 or znver4.
- For MangoHud, run `ARTITUX_SYSROOT_PACKAGES=mangohud artitux --sysroot` once.
  Enable MangoHud in Faugus or set `MANGOHUD=1`. Artitux uses the generic
  Vulkan layer and skips the host MangoHud OpenGL preload. This supports
  Vulkan games, including games using DXVK or vkd3d-proton.
- For extra generic libraries, set `ARTITUX_SYSROOT_PACKAGES` to a
  space-separated list of Arch package names. Rebuilds remember the list.
  Include `mangohud` in the list to keep it. Set the value to an empty string to clear it.
  Include the matching `lib32-` packages if needed. Pacman resolves dependencies.
  The Steam Runtime chooses which libraries to import. Adding a package
  does not automatically make every host wrapper or preload compatible.
- `ARTITUX_SYSROOT=0` turns this off for one game.

Option 2 does not help on these systems: turning AVX-512 off for the whole
system breaks their packages everywhere.

The idea of a private generic library set comes from
[Pingu Launcher](https://github.com/MagicalBroccoli/Pingu-Launcher).

## Option 2: Set `XCR0` to `0x7` with a kernel parameter

If you prefer not to install a kernel module, you can disable AVX-512 and PKU
systemwide at boot. Check which features your CPU exposes:

```sh
grep -owE 'avx512f|ospke' /proc/cpuinfo | sort -u
```

Add a `clearcpuid` kernel parameter for each listed feature:

- Both: `clearcpuid=avx512f,pku`
- Only `ospke`: `clearcpuid=pku`
- Only `avx512f`: `clearcpuid=avx512f`
- Neither: `XCR0` is already `0x7`. No change is needed.

Reboot, then run `artitux --check` to confirm `XCR0` reports `ok`.
