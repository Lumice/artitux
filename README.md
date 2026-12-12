# Artitux

[![Latest release](https://img.shields.io/github/v/release/Lumice/artitux)](https://github.com/Lumice/artitux/releases/latest)
[![Check](https://github.com/Lumice/artitux/actions/workflows/check.yml/badge.svg)](https://github.com/Lumice/artitux/actions/workflows/check.yml)
[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-blue)](LICENSE)

Artitux is a fork of [LinUwUx](https://github.com/brcly/linuwux-runtime) for
Artifact releases. It loads into the game through `LD_PRELOAD` and works with
stock Proton and Wine. It does not patch the Proton installation or the game
executable. If a game already works with LinUwUx, use LinUwUx.

## Quick start

1. Install Artitux:

   ```sh
   curl -fsSL https://raw.githubusercontent.com/Lumice/artitux/main/install.sh | bash
   ```

2. Check your system:

   ```sh
   ~/.local/bin/artitux --check
   ```

   If a line shows `FAIL`, fix it before you continue. See
   [Requirements](#requirements).

3. In Steam, set the game's launch options to:

   ```text
   /home/USERNAME/.local/bin/artitux %command%
   ```

   Replace `USERNAME` with your user name. For other launchers, Gamescope and
   MangoHud, see [docs/launchers.md](docs/launchers.md).

## Confirmed titles

- Football Manager 27 v27.0.1.2494769 (GE-Proton11-9 via Faugus)
- Planet Zoo 2 v1.0.10
- Anno 117: Pax Romana v3.0.1
- Assassin's Creed Black Flag Resynced Title Update 1.0.8
- F1 25 v1.0.141.7865
- Crimson Desert
- Stellar Blade
- Final Fantasy Resonance v1.0.1.0
- Phantom Blade Zero build 26367565 (VBS 2.0; Artitux is not needed for the
  Proper release)
- Rayman Legends Retold
- Rayman Origins Enhanced Edition (VBS 2.0)
- South Park: The Fractured But Whole

VBS 2.0 support is experimental. Rayman Origins Enhanced Edition needs it. See
[VBS 2.0](#vbs-20).

## Requirements

- x86-64 Linux with glibc 2.34 or newer
- A 64-bit Wine or Proton (Valve Proton, Proton Experimental, GE-Proton or
  UMU), or a modern WoW64 setup
- CPUID faulting, FSGSBASE in user space, and UMIP disabled or handled.
  `artitux --check` checks all of these:
  - **UMIP**: Intel 9th generation and newer and AMD Ryzen 3000 and newer
    usually have it. Load `umip_patch`, or install the optional
    [artitux_kmod](kmod/README.md) module if you want per-process UMIP handling
    (it also handles per-process `XCR0 = 0x7` for VBS 2.0). The `clearcpuid=514`
    kernel parameter also works for VBS 1.9 games and needs no module, so it
    suits Secure Boot systems that cannot enroll a custom key (tested with
    Rayman Legends Retold). It turns UMIP off for the whole system, so any
    program can read the kernel's GDT and IDT addresses. It does not set
    `XCR0`, so VBS 2.0 games still need the setup in [VBS 2.0](#vbs-20).
  - **CPUID faulting**: AMD AM4 CPUs up to the Ryzen 5000 series and the Steam
    Deck need the `cpuid_fault_emulation` DKMS module (not included). It needs
    the kernel headers and AMD virtualization enabled in the firmware. The module
    conflicts with AMD KVM. Keep it installed with DKMS and load it on demand
    when no VMs are using KVM. See the [CPUID Fault Emulation project](https://github.com/dnmodder/cpuid-fault-emulation)
    for its systemd service and how to restore KVM after playing.

Native 32-bit Wine processes cannot load the library and may print a
`wrong ELF class` warning.

## VBS 2.0

Rayman Origins Enhanced Edition is a VBS 2.0 release, so it needs the `XCR0`
setup below. Apart from the older Phantom Blade Zero build, the other confirmed
titles use VBS 1.9 and do not need it.

Artitux selects VBS 1.9 or VBS 2.0 mode by itself. VBS 2.0 releases need the
CPU state XCR0 to be `0x7`. The `XCR0` line in `artitux --check` shows whether
your system is ready. You can either install the included
[artitux_kmod](kmod/README.md) module to apply `XCR0 = 0x7` only to VBS 2.0
games while keeping AVX-512 enabled for everything else, or use a `clearcpuid`
kernel parameter. See [docs/vbs-2.0.md](docs/vbs-2.0.md) for setup steps.
On systems built for AVX-512, such as CachyOS with its `znver4` or `v4`
repositories, VBS 2.0 also needs `artitux --sysroot` (same page).

## 16 CPUs

Artifact always tells the game it has 16 CPUs, and its token accepts no other
count. Some games break when Wine sees a different number (Planet Zoo 2 hangs
at startup), so Artitux shows Wine exactly 16: the first 16 on larger CPUs, and
your threads repeated on smaller ones.

Other games, such as Assassin's Creed Black Flag, work with more. To give a game
all of your CPUs, add `ARTITUX_CPU_CAP=0` before the wrapper in its launch
options. If the game then hangs or shows a white screen, remove it again. See
[docs/configuration.md](docs/configuration.md#set-automatically).

## Troubleshooting

- Run `~/.local/bin/artitux --check` first, especially after a reboot.
- An Artifact dialog such as `Intercepted DeleteFileW` usually means that a
  prerequisite is missing. Run `artitux --check` before changing game files.
- A dialog that says to run `VBS.cmd` means a VBS 2.0 game and XCR0 is not
  `0x7`. See [docs/vbs-2.0.md](docs/vbs-2.0.md).
- An error about a missing Visual C++ runtime: with Steam closed, run
  `protontricks APPID vcrun2022` for the game's prefix.
- `artitux: command not found`: use the full path.
- If Rayman Legends Retold crashes or stays on a black screen with GE-Proton11-17,
  update Artitux. GE-Proton11-15 also worked in our tests.
- The game does not start: try it with no other wrappers, and make sure a
  sandboxed launcher can see the wrapper and the library.

To collect a debug log, use:

```text
ARTITUX_DEBUG=1 ARTITUX_LOG=/tmp/artitux.log PROTON_LOG=1 /home/USERNAME/.local/bin/artitux %command%
```

Then open a
[bug report](https://github.com/Lumice/artitux/issues/new?template=bug_report.yml)
with the output of `artitux --version` and `--check`, the Artitux log, and the
Proton or launcher log. All settings are listed in
[docs/configuration.md](docs/configuration.md). See
[CONTRIBUTING.md](CONTRIBUTING.md) for pull requests and building from source,
and [SECURITY.md](SECURITY.md) for security issues.

## Uninstall

```sh
rm -f "$HOME/.local/bin/artitux" "$HOME/.local/share/artitux/Artitux.so"
```

If you installed with `--global`, also remove `/usr/local/bin/artitux`. Then
remove `artitux` from your launch options.

If you also installed the optional kernel module, close any games using it and
run `sudo make -C kmod uninstall-dkms` from the Artitux source directory.
See the [kernel module uninstall instructions](kmod/README.md#uninstall).

## AI disclosure

AI coding assistants helped develop this fork. Changes are checked with
builds, automated tests, and live game tests where applicable.

## License and credits

Artitux is distributed under the terms in [LICENSE](LICENSE) (AGPL-3.0).

Artitux is a fork of [LinUwUx](https://github.com/brcly/linuwux-runtime) by
brcly (`Copyright (C) 2026 LinUwUx`, AGPL-3.0). Lumice forked and modified it
in November 2026.
