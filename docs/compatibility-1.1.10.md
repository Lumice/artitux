# Artitux 1.1.10 compatibility and testing

## MangoHud with the optional Arch sysroot

For Vulkan games, rebuild the sysroot once with MangoHud included.
If you use other extra packages, quote the full space-separated list,
for example `ARTITUX_SYSROOT_PACKAGES="mangohud lib32-mangohud"`.

```sh
ARTITUX_SYSROOT_PACKAGES=mangohud ~/.local/bin/artitux --sysroot
```

**Enable MangoHud** in Faugus or set `MANGOHUD=1`.

Artitux uses the sysroot’s Vulkan layer and keeps the host OpenGL shim out of Wine. GameMode registers the launcher process on the host. See [launcher options](launchers.md) and [sysroot setup](vbs-2.0.md#systems-built-for-avx-512-cachyos-znver4-and-v4).

## Kernel module

If you use the optional module, follow the [DKMS instructions](../kmod/README.md#install) with the [1.1.10 source](https://github.com/Lumice/artitux/archive/refs/tags/v1.1.10.tar.gz).

> [!NOTE]
> If the installer warns that the old module is still loaded because it
> was busy, reboot to load the new build.

Version 0.1.6 supports additional kernel FPU return paths and fixes an intermittent change to XCR0 after an interrupt uses the FPU.

## Launcher and runtime

- Each launcher points to a verified library so an interrupted update cannot pair it with the wrong version.
- Game detection handles mixed-case DLL names and checks past helper executables. Proton launchers using versioned Python interpreters retain their normal CPU features during startup.
- Sysroot checks detect missing libraries and outdated NVIDIA drivers. Rebuilds remember extra packages.
- Wine counter lookup handles export names near the end of an image. Debug logs report when Wine’s shared clock stalls and recovers.

## Test coverage

- **Kernel tests** — KVM tests covered FPU returns on openSUSE 7.3.7 and CachyOS 7.3.8, 7.4-rc5 and 7.4-rc7. A separate software-emulated guest tested UMIP.
- **Proton smoke test** — Verified GameMode registration, MangoHud layer loading and Vulkan device creation using llvmpipe.

The smoke test used software rendering. None of these tests used a physical GPU or ran a full game.
