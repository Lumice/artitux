# VBS 2.0

> [!NOTE]
> Rayman Origins Enhanced Edition is a VBS 2.0 release and needs this setup.
> For VBS 1.9 games you can skip this page and do not need `artitux_kmod`
> unless you want per-process UMIP handling.

## How Artitux selects the mode

Artitux selects VBS 2.0 automatically when `artifact.dll` contains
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

Use this option to keep AVX-512 and PKU available to your other apps and
VBS 1.9 games. The [kernel module](../kmod/README.md) sets `XCR0` to `0x7`
only for VBS 2.0 games. It also handles UMIP (`SGDT` and `SIDT`).

### 1. Get the module

Install Git, DKMS and the headers for your running kernel using your
distribution’s package manager. If you already have a copy of the Artitux
repository, open a terminal in its root directory and skip the clone step.

```sh
git clone https://github.com/Lumice/artitux.git
cd artitux
```

<details>
<summary>Optional — Test the module in a virtual machine</summary>

If you have QEMU/KVM installed, you can test the module with your installed
kernel in a disposable virtual machine before installing it on your system.

```sh
make -C kmod vm-test
```

</details>

### 2. Install or update the module

```sh
sudo make -C kmod install-dkms
```

This also loads the module automatically at boot. If you use Secure Boot,
DKMS signs the module automatically when MOK signing is configured.

### 3. Check that Artitux is ready

If you installed Artitux before `v1.1.1`, run `./install.sh` again first.
Older launchers can’t use the module.

```sh
~/.local/bin/artitux --check
```

Look for **`ok` on both the `UMIP` and `XCR0` lines**. If `XCR0` shows
`info` and asks for `--sysroot`, complete the extra setup below and check again.

> [!IMPORTANT]
> If your system uses packages built for AVX-512, including the CachyOS
> `znver4` or `v4` repositories, follow the
> [extra setup steps below](#systems-built-for-avx-512-cachyos-znver4-and-v4)
> before launching the game.

### 4. Set the Steam launch options

In Steam, right-click the game and open **Properties → General → Launch Options**.
Paste this line and replace `USERNAME` with your Linux username.

```text
/home/USERNAME/.local/bin/artitux %command%
```

Launch the game as usual. Artitux handles UMIP automatically and detects
when a game needs `XCR0 = 0x7`. You can also force this setting with
`ARTITUX_XCR0=1` or `ARTITUX_VBS20=1`.

<details>
<summary>Optional — Unload or uninstall the module</summary>

Close all games using the module first. To unload it until the next boot, run

```sh
sudo modprobe -r artitux_kmod
```

To uninstall it, run this from the Artitux repository directory.

```sh
sudo make -C kmod uninstall-dkms
```

</details>

### Systems built for AVX-512 (CachyOS `znver4` and `v4`)

**You only need this extra setup if your system packages require AVX-512.**
This includes CachyOS installations using the `znver4` or `v4` repositories.
You can skip this section if your CPU supports AVX-512 but your packages
don’t require it.

> [!WARNING]
> **Keep using Option 1 on these systems.** Option 2 disables AVX-512
> system-wide, which can cause programs across your system to crash.

VBS 2.0 games run with AVX-512 disabled. If they load system libraries that
require it, they can crash with an illegal instruction (`SIGILL`) before
Wine even starts. Artitux can use a separate set of compatible libraries
called a *sysroot* while leaving your system libraries in place.

#### 1. Create the sysroot

On Arch Linux or CachyOS, run this once as your regular user, without `sudo`.

```sh
~/.local/bin/artitux --sysroot
```

Artitux downloads and verifies the libraries, then saves them in
`~/.local/share/artitux/sysroot`.

> [!IMPORTANT]
> **NVIDIA users** — Run the same command after every NVIDIA driver update.
> The sysroot contains a copy of your driver files. The launcher and
> `~/.local/bin/artitux --check` will remind you when they need updating.

#### 2. Choose a compatible Proton build

Select **Valve’s Proton** or **GE-Proton** in your launcher. Avoid builds
optimized for `x86-64-v4` or `znver4`, which can require AVX-512.

Launch the game as usual. Artitux automatically provides the sysroot to
the Steam Linux Runtime for VBS 2.0 games in Steam and umu-based launchers
such as Faugus, Lutris and Heroic.

#### Troubleshooting and optional settings

<details>
<summary>The XCR0 check says unknown, or the game still crashes</summary>

If `~/.local/bin/artitux --check` reports `unknown` for `XCR0`, make sure
both `bash` and `python3` are available, then run the check again.

The check tests programs on your system without changing your Wine prefix.
It doesn’t run Proton inside the container. If the check passes but the
game still crashes, set `ARTITUX_DEBUG=1` for the game to log startup
`XCR0` values and any errors when applying the change.

</details>

<details>
<summary>Enable MangoHud for Vulkan games</summary>

Run this once, then enable MangoHud in Faugus or set `MANGOHUD=1` for the game.

```sh
ARTITUX_SYSROOT_PACKAGES=mangohud ~/.local/bin/artitux --sysroot
```

If you already added extra packages, include them in the same list.
Artitux uses the generic MangoHud Vulkan layer and skips the system’s
MangoHud OpenGL preload. This works with Vulkan games, including those
using DXVK or vkd3d-proton.

</details>

<details>
<summary>Add or remove extra packages</summary>

Set `ARTITUX_SYSROOT_PACKAGES` to a space-separated list of Arch package
names when running `~/.local/bin/artitux --sysroot`.

- Include matching `lib32-` packages if needed. Pacman resolves dependencies.
- Rebuilds remember your list. When replacing it, include `mangohud` to
  keep MangoHud, or use an empty string to clear the entire list.

The Steam Runtime decides which libraries to import. Some system wrappers
and preloads may still be incompatible even after you add their packages.

</details>

<details>
<summary>Change the sysroot location or disable it for one game</summary>

To store the sysroot elsewhere, set `ARTITUX_SYSROOT` to the same absolute
path when building the sysroot, running checks and launching the game. To disable the sysroot for one game, set
`ARTITUX_SYSROOT=0` for that game.

</details>

<details>
<summary>How Artitux builds and uses the sysroot</summary>

Artitux downloads generic Arch packages for glibc, Mesa and Vulkan,
including 32-bit libraries and dependencies. It verifies package signatures
with `archlinux-keyring`.

Before rebuilding, Artitux checks for its marker in the existing directory.
It uses `flock` to prevent simultaneous updates. If replacement fails,
Artitux restores the previous copy or tells you where it was saved.

On supported launch paths, Artitux delays the `XCR0` change through the
umu launcher script and Proton. Python and the Steam Runtime launcher
service keep their normal CPU features. Wine and the game run with
`XCR0 = 0x7`.

</details>

The idea of a private generic library set comes from
[Pingu Launcher](https://github.com/MagicalBroccoli/Pingu-Launcher).

## Option 2: Set `XCR0` to `0x7` with a kernel parameter

> [!WARNING]
> Kernel parameters affect every program on your system. If your packages
> require AVX-512, use [Option 1](#option-1-keep-avx-512-with-artitux_kmod-recommended).

### 1. Check your CPU settings

```sh
~/.local/bin/artitux --check
```

If both `XCR0` and `UMIP` show `ok`, skip the remaining steps.
If the check reports that your CPU lacks AVX, this option won’t help.

### 2. Choose the boot parameters for your system

- **XCR0** — If the launcher prints `clearcpuid=...`, use the exact value
  it gives you. It lists the features to disable on your CPU, which can
  include AVX-512 (`avx512f`), protection keys (`pku`) and AMX (`amx_tile`).
- **UMIP** — If this line shows `FAIL`, review the
  [UMIP options](../README.md#if-the-umip-check-fails). Disabling UMIP
  system-wide lets any program read the kernel’s GDT and IDT addresses.

If you choose to disable UMIP, include `514` in the same comma-separated
list. For example, if the launcher suggests `clearcpuid=avx512f,pku`,
the combined parameter is `clearcpuid=avx512f,pku,514`. If only UMIP
needs changing, use `clearcpuid=514`.

### 3. Verify the result

After changing your kernel boot parameters, reboot and run
`~/.local/bin/artitux --check` again. Confirm that both `XCR0` and
`UMIP` report `ok`.
