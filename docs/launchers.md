# Launchers

Launchers often do not use your shell's `PATH`, so use the full path
`/home/USERNAME/.local/bin/artitux`. Replace `USERNAME` with your user name.

## Steam

Add this line under **Properties > Launch Options**:

```text
/home/USERNAME/.local/bin/artitux %command%
```

Put environment variables before it, for example
`PROTON_LOG=1 /home/USERNAME/.local/bin/artitux %command%`. Flatpak Steam
needs permission to run the wrapper and read `~/.local/share/artitux/Artitux.so`.

## Gamescope and MangoHud

For normal launches, put `artitux` before the game command:

```text
mangohud /home/USERNAME/.local/bin/artitux %command%
MANGOHUD=1 /home/USERNAME/.local/bin/artitux %command%
```

For VBS 2.0 with a [sysroot](vbs-2.0.md#systems-built-for-avx-512-cachyos-znver4-and-v4),
run `ARTITUX_SYSROOT_PACKAGES=mangohud artitux --sysroot` once. Use the Faugus MangoHud checkbox or
`MANGOHUD=1` for Vulkan. The host OpenGL shim can crash on AVX-512 systems.

With Gamescope, put `artitux` before Gamescope so it stays loaded:

```text
/home/USERNAME/.local/bin/artitux gamescope -f -- %command%
/home/USERNAME/.local/bin/artitux gamescope --mangoapp -f -- %command%
```

## Other launchers

- Faugus Launcher: In **Tools > Launch Settings**, set **Launch Arguments**
  (not **Game Arguments**) to `/home/USERNAME/.local/bin/artitux`, without
  `%command%`. For Gamescope, use `/home/USERNAME/.local/bin/artitux gamescope --`.
- Lutris: Open **Configure > Advanced options > System options**. Set **Command
  prefix** to `/home/USERNAME/.local/bin/artitux`.
- Heroic, Bottles, and other frontends: Put `/home/USERNAME/.local/bin/artitux`
  in the game's **Wrapper** or **Command prefix** field.

If a launcher accepts only environment variables, set
`LD_PRELOAD=/home/USERNAME/.local/share/artitux/Artitux.so`. The path must not
contain spaces or colons. This loads the library directly. Use the wrapper if
you need it to read the game's Steam app ID, arm the per-process kernel module,
or filter the Steam overlay from Gamescope's preload list.

## Wine

When starting Wine directly, you can give it a relative path from the game
directory, for example `~/.local/bin/artitux wine ./game.exe`.

## Installer options

The installer checks the library format and tests that it loads before
replacing your installation. For releases after v1.1.6 it also compares the
download size and SHA-256 checksum with `Artitux.so.manifest` from the same
release. If `artitux --check` reports a checksum mismatch, reinstall to get
a matching launcher and library. The wrapper points to a specific library
under `~/.local/share/artitux/releases/`. Direct preload users can keep using
`~/.local/share/artitux/Artitux.so`, which links to the current build.
The installer uses `flock` to serialize concurrent updates.

To install a specific release, set `ARTITUX_VERSION`. Replace `vX.Y.Z` with a
published release tag:

```sh
curl -fsSL https://raw.githubusercontent.com/Lumice/artitux/vX.Y.Z/install.sh | env ARTITUX_VERSION=vX.Y.Z bash
```

The installer writes `~/.local/bin/artitux` and
`~/.local/share/artitux/Artitux.so` and needs no root access. To also create
`/usr/local/bin/artitux`, pass `--global` (asks for `sudo`):

```sh
curl -fsSL https://raw.githubusercontent.com/Lumice/artitux/main/install.sh | bash -s -- --global
```
