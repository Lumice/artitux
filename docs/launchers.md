# Launchers

Launchers often do not use your shell’s `PATH`, so use the full path
`/home/USERNAME/.local/bin/artitux`. Replace `USERNAME` with your user name.

## Steam

Right-click the game, open **Properties → General → Launch Options** and paste this line.

```text
/home/USERNAME/.local/bin/artitux %command%
```

Put environment variables before it, for example
`PROTON_LOG=1 /home/USERNAME/.local/bin/artitux %command%`. Flatpak Steam
needs permission to run the wrapper and read `~/.local/share/artitux/Artitux.so`.

## Gamescope and MangoHud

Choose **one** Steam launch option from the table. Replace `USERNAME` with
your Linux username.

| Setup | Launch options |
| --- | --- |
| MangoHud wrapper (without a sysroot) | `mangohud /home/USERNAME/.local/bin/artitux %command%` |
| MangoHud via environment variable | `MANGOHUD=1 /home/USERNAME/.local/bin/artitux %command%` |
| Gamescope | `/home/USERNAME/.local/bin/artitux gamescope -f -- %command%` |
| Gamescope with MangoApp | `/home/USERNAME/.local/bin/artitux gamescope --mangoapp -f -- %command%` |

Keep Artitux before Gamescope so it stays loaded.

> [!IMPORTANT]
> For Vulkan games using a [VBS 2.0 sysroot](vbs-2.0.md#systems-built-for-avx-512-cachyos-znver4-and-v4),
> [add MangoHud to the sysroot](compatibility-1.1.10.md#mangohud-with-the-optional-arch-sysroot)
> first. Choose the `MANGOHUD=1` row or the Faugus MangoHud checkbox. The system’s
> OpenGL shim can crash on AVX-512 systems.

## Other launchers

Enter `/home/USERNAME/.local/bin/artitux` in the field below. Leave out
`%command%`.

| Launcher | Where to enter the path |
| --- | --- |
| Faugus | **Tools → Launch Settings → Launch Arguments**. Leave **Game Arguments** unchanged. |
| Lutris | **Configure → Advanced options → System options → Command prefix** |
| Heroic, Bottles and similar launchers | The game’s **Wrapper** or **Command prefix** field |

For Gamescope in Faugus, use `/home/USERNAME/.local/bin/artitux gamescope --`.

### Launchers with environment variables only

If a launcher accepts only environment variables, set
`LD_PRELOAD=/home/USERNAME/.local/share/artitux/Artitux.so`. The path must not
contain spaces or colons. This loads the library directly. Use the wrapper if
you need it to read the game’s Steam app ID, arm the per-process kernel module,
or filter the Steam overlay from Gamescope’s preload list.

## Wine

From the game directory, replace `game.exe` with the executable name.

```sh
~/.local/bin/artitux wine ./game.exe
```

## Installer options

### Install a specific release

To install a specific release, set `ARTITUX_VERSION`. Replace `vX.Y.Z` with a
published release tag:

```sh
curl -fsSL https://raw.githubusercontent.com/Lumice/artitux/vX.Y.Z/install.sh | env ARTITUX_VERSION=vX.Y.Z bash
```

### Add a global command

The installer writes `~/.local/bin/artitux` and
`~/.local/share/artitux/Artitux.so` and needs no root access. To also create
`/usr/local/bin/artitux`, pass `--global` (asks for `sudo`):

```sh
curl -fsSL https://raw.githubusercontent.com/Lumice/artitux/main/install.sh | bash -s -- --global
```

### How updates work

The installer checks the library format and tests that it loads before
replacing your installation. For releases after v1.1.6 it also compares the
download size and SHA-256 checksum with `Artitux.so.manifest` from the same
release. If `~/.local/bin/artitux --check` reports a checksum mismatch, reinstall to get
a matching launcher and library. The wrapper points to a specific library
under `~/.local/share/artitux/releases/`. Direct preload users can keep using
`~/.local/share/artitux/Artitux.so`, which links to the current build.
The installer uses `flock` to serialize concurrent updates.
