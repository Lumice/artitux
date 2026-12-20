# Artitux

[![Latest release](https://img.shields.io/github/v/release/Lumice/artitux)](https://github.com/Lumice/artitux/releases/latest)
[![Check](https://github.com/Lumice/artitux/actions/workflows/check.yml/badge.svg)](https://github.com/Lumice/artitux/actions/workflows/check.yml)
[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-blue)](LICENSE)

Artitux is a fork of [LinUwUx](https://github.com/brcly/linuwux-runtime) for
Artifact releases. It works with stock Proton and Wine by loading a library
through `LD_PRELOAD`. Your game executable and Proton installation stay unchanged.
If your game already works with LinUwUx, keep using it.

[Confirmed titles](#confirmed-titles) · [Requirements](#requirements) ·
[Launchers](docs/launchers.md) · [Configuration](docs/configuration.md) ·
[Troubleshooting](#troubleshooting)

## Quick start

1. **Install Artitux** for your user account.

   ```sh
   curl -fsSL https://raw.githubusercontent.com/Lumice/artitux/main/install.sh | bash
   ```

2. **Check your system** before launching a game.

   ```sh
   ~/.local/bin/artitux --check
   ```

   If a line shows `FAIL`, fix it before you continue. See
   [Requirements](#requirements).

   For [VBS 2.0 games](#vbs-20), also check the `XCR0` line.

3. **Set your Steam launch options.** Right-click the game, open
   **Properties → General → Launch Options** and paste this line.

   ```text
   /home/USERNAME/.local/bin/artitux %command%
   ```

   Replace `USERNAME` with your user name. For other launchers, Gamescope and
   MangoHud, see [the launcher guide](docs/launchers.md).

## Confirmed titles

- Football Manager 27 v27.0.1.2494769 (GE-Proton11-9 via Faugus)
- Planet Zoo 2 v1.0.10
- Anno 117: Pax Romana v3.0.1
- Assassin’s Creed Black Flag Resynced Title Update 1.0.8
- F1 25 v1.0.141.7865
- Crimson Desert
- Stellar Blade
- Final Fantasy Resonance v1.0.1.0
- Phantom Blade Zero build 26367565 (VBS 2.0; Artitux is not needed for the
  Proper release)
- Rayman Legends Retold
- Rayman Origins Enhanced Edition (VBS 2.0)
- South Park: The Fractured But Whole
- Planet Coaster 2
- Sonic Racing: CrossWorlds

VBS 2.0 support is experimental. Rayman Origins Enhanced Edition needs it. See
[VBS 2.0](#vbs-20).

## Requirements

- x86-64 Linux with glibc 2.34 or newer
- A 64-bit Wine or Proton (Valve Proton, Proton Experimental, GE-Proton or
  UMU), or a modern WoW64 setup
- User-space FSGSBASE, CPUID faulting and either disabled or handled UMIP

Run `~/.local/bin/artitux --check` to see which requirements need attention.
Native 32-bit Wine processes can’t load the library and may print
`wrong ELF class`.

### If the UMIP check fails

Most Intel CPUs from the 9th generation onward and AMD CPUs from the
Ryzen 3000 series onward support UMIP. Choose one of these options.

- **Per game** — Install [artitux_kmod](kmod/README.md). It can also set
  `XCR0 = 0x7` for VBS 2.0 games.
- **Existing module** — Load `umip_patch` if you use it.
- **Without a module** — For VBS 1.9, the kernel parameter `clearcpuid=514`
  works on Secure Boot systems where you can’t enroll a custom key.
  We tested this with Rayman Legends Retold.

> [!WARNING]
> `clearcpuid=514` disables UMIP system-wide. Any program can then read the
> kernel’s GDT and IDT addresses. This setting leaves `XCR0` unchanged.

### If the CPUID faulting check fails

AMD AM4 CPUs through Ryzen 5000 and the Steam Deck need the separate
[`cpuid_fault_emulation` DKMS module](https://github.com/dnmodder/cpuid-fault-emulation).

1. Install your kernel headers and enable AMD virtualization in the firmware.
2. Install the module with DKMS. It conflicts with AMD KVM, so load it
   only when no virtual machines are using KVM.
3. Follow the project’s instructions for its systemd service and for
   restoring KVM after playing.

## VBS 2.0

**Experimental support** applies to Rayman Origins Enhanced Edition and
Phantom Blade Zero build 26367565. The other confirmed titles use VBS 1.9
and can skip this setup.

Artitux detects the mode automatically. VBS 2.0 requires `XCR0 = 0x7`.
If the `XCR0` line in `~/.local/bin/artitux --check` doesn’t show `ok`, follow the
[VBS 2.0 setup guide](docs/vbs-2.0.md) to choose between the per-game
kernel module and a system-wide kernel parameter.

> [!IMPORTANT]
> If your packages require AVX-512, as with CachyOS `znver4` or `v4`, use
> the module and [set up the sysroot](docs/vbs-2.0.md#systems-built-for-avx-512-cachyos-znver4-and-v4).

## 16 CPUs

Artifact always tells the game it has 16 CPUs, and its token accepts no other
count. Some games break when Wine sees a different number (Planet Zoo 2 hangs
at startup), so Artitux shows Wine exactly 16: the first 16 on larger CPUs, and
your threads repeated on smaller ones.

Other games, such as Assassin’s Creed Black Flag, work with more. To give a game
all of your CPUs, add `ARTITUX_CPU_CAP=0` before the wrapper in its launch
options. If the game then hangs or shows a white screen, remove it again. See
[docs/configuration.md](docs/configuration.md#set-automatically).

## Troubleshooting

Run `~/.local/bin/artitux --check` first, especially after a reboot.

| Symptom | What to try |
| --- | --- |
| `Intercepted DeleteFileW` or another Artifact dialog | Check for missing [requirements](#requirements) before changing game files. |
| A prompt to run `VBS.cmd` | Follow the [VBS 2.0 guide](docs/vbs-2.0.md) to set `XCR0` to `0x7`. |
| Missing Visual C++ runtime | Close Steam. Run `protontricks -l` to find the game’s prefix ID, then replace `APPID` in `protontricks APPID vcrun2022` with that ID. For other launchers, install `vcrun2022` with their prefix tools. |
| `artitux: command not found` | Use the full path `~/.local/bin/artitux` in your terminal. |
| The game won’t start | Remove other wrappers. If the launcher runs in a sandbox, check that it can access the wrapper and library. |

### Report a bug

To collect logs, replace `USERNAME` and use these Steam launch options.

```text
ARTITUX_DEBUG=1 ARTITUX_LOG=/tmp/artitux.log PROTON_LOG=1 /home/USERNAME/.local/bin/artitux %command%
```

Reproduce the problem, then [open a bug report](https://github.com/Lumice/artitux/issues/new?template=bug_report.yml).
Remove private information before attaching the following.

- Output from `~/.local/bin/artitux --version` and `~/.local/bin/artitux --check`
- The Artitux log at `/tmp/artitux.log`
- The Proton or launcher log

For build instructions and pull requests, see [Contributing](CONTRIBUTING.md).
Report security issues [privately](SECURITY.md).

## Uninstall

Close the games and remove Artitux from their launch options. Remove the
launcher and library link with the following command.

```sh
rm -f "$HOME/.local/bin/artitux" "$HOME/.local/share/artitux/Artitux.so"
```

If you installed with `--global`, also remove `/usr/local/bin/artitux`.

To reclaim disk space, remove the downloaded builds in
`~/.local/share/artitux/releases/`. If you created a sysroot, remove
`~/.local/share/artitux/sysroot/` or your custom `ARTITUX_SYSROOT` directory
after checking that it contains the `.artitux-sysroot` marker and no personal files.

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
