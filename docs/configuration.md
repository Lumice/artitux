# Configuration

Put per-game settings before the Artitux command in your game’s launch options.
For example, to enable diagnostics in Steam, replace `USERNAME` below.

```text
ARTITUX_DEBUG=1 /home/USERNAME/.local/bin/artitux %command%
```

Remove a per-game setting to restore its default. For other launchers, see the
[launcher guide](launchers.md).

## VBS mode and kernel module

| Variable | Effect |
| --- | --- |
| `ARTITUX_VBS20=1` or `0` | Forces VBS 2.0 or VBS 1.9 mode instead of the automatic choice. See [vbs-2.0.md](vbs-2.0.md) |
| `ARTITUX_XCR0=1` or `0` | Forces or disables per-process `XCR0 = 0x7` via `artitux_kmod` (`/dev/artitux`) |
| `ARTITUX_UMIP=0` | Disables per-process UMIP arming via `artitux_kmod` (`/dev/artitux`) |

## Sysroot

Set `ARTITUX_SYSROOT_PACKAGES` and `ARTITUX_SYSROOT_MIRROR` when running
`~/.local/bin/artitux --sysroot`. These settings have no effect in game
launch options. Omitting the package list reuses the saved list. To clear it,
run `ARTITUX_SYSROOT_PACKAGES="" ~/.local/bin/artitux --sysroot`.

For a custom directory, set `ARTITUX_SYSROOT` to the same absolute path
when building, checking and launching each game.

| Variable | Effect |
| --- | --- |
| `ARTITUX_SYSROOT=0` or a path | Use `0` to disable the sysroot for one game or an absolute path to select its directory. See [vbs-2.0.md](vbs-2.0.md#systems-built-for-avx-512-cachyos-znver4-and-v4) |
| `ARTITUX_SYSROOT_PACKAGES` | Adds a space-separated list of generic Arch packages and their dependencies when building the sysroot. Rebuilds reuse this list. Set it to an empty string to reset. Include `mangohud` for the Vulkan layer on both architectures. |
| `ARTITUX_SYSROOT_MIRROR=URL` | Arch Linux mirror for `~/.local/bin/artitux --sysroot` (default `https://geo.mirror.pkgbuild.com`) |

## Game compatibility

| Variable | Effect |
| --- | --- |
| `ARTITUX_STEAM_IDS=0` | Turns off the [Steam app ID](#steam-app-id) handling |
| `ARTITUX_CPU_CAP=0` | Shows Wine all of your CPUs instead of exactly 16. See [Set automatically](#set-automatically) |
| `ARTITUX_WINE_FIXES=0` | Turns off the fixes for newer Wine builds. See [Set automatically](#set-automatically) |
| `ARTITUX_WIN32U_FREE_GUARD=1` | Guards against a duplicate `free` in `win32u` |

## Diagnostics

| Variable | Effect |
| --- | --- |
| `ARTITUX_DEBUG=1` | Turns on diagnostics |
| `ARTITUX_LOG=/absolute/path.log` | Writes diagnostics to this file when `ARTITUX_DEBUG=1` is set |
| `ARTITUX_RESOLVER_BRIDGE=0` | Diagnosis only. Artifact games need the bridge |
| `ARTITUX_SYSCALL_LEAK_TRAP=0` | Diagnosis only. Turns off the guard against Windows syscalls that slip past Wine’s syscall dispatch |

## Set automatically

Artitux sets `PROTON_DISABLE_LSTEAMCLIENT=1` unless it is already set.

### CPU count

Artifact always reports 16 CPUs, so Artitux also sets `WINE_CPU_TOPOLOGY` to
give Wine 16 CPUs. On CPUs with more than 16 threads it uses the first 16. On
CPUs with fewer than 16 threads (such as the Steam Deck) it repeats the
available threads. Without this, Planet Zoo 2 stops at startup on larger CPUs,
and Rayman Legends Retold shows "Initialization error 5" on smaller ones. Your
own `WINE_CPU_TOPOLOGY` value takes precedence.

Not every game needs this. Assassin’s Creed Black Flag, for example, runs fine
when Wine sees more CPUs than Artifact reports. To give such a game all of
your CPUs, set `ARTITUX_CPU_CAP=0` in its launch options. If the game then
stops at startup or shows a white screen, remove it again.

### Wine workarounds

Since v1.1.6, Artitux automatically fixes the startup crash and black screen
that affected Rayman Legends Retold with GE-Proton11-17. No launch options
are needed for this fix.

On matching Wine builds, Artitux restores earlier behavior for
thread stacks and exception handling. For Rayman Legends Retold, it also
reads DLL versions from the libraries Wine loaded. These changes apply in
memory and leave the installed Proton files untouched. Set
`ARTITUX_WINE_FIXES=0` to turn off all three workarounds for troubleshooting.

## Steam app ID

Steam releases include a `steam_settings/steam_appid.txt` file next to the
game’s `.exe`. The wrapper reads the app ID from that file and passes it to the
game. Without this, games added to Steam as non-Steam games can close at
startup. F1 25 is one of them.

To turn this off, set `ARTITUX_STEAM_IDS=0`.
