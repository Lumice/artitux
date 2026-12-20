# artitux_kmod

The optional Artitux kernel module lets you apply CPU settings to individual
games while keeping AVX-512 available to other programs.

- **VBS 2.0** games such as Rayman Origins Enhanced Edition need `XCR0 = 0x7`.
  See the [setup guide](../docs/vbs-2.0.md) for the module and kernel parameter options.
- **VBS 1.9** games only need this module if you want per-process UMIP
  handling for `SGDT` and `SIDT` in place of `umip_patch`.

## Install

### 1. Check prerequisites

- Install Git, DKMS and Make.
- Run `uname -r` and install the headers for that kernel.
- Use the compiler that built your kernel. Install GCC for GCC builds or
  Clang and LLVM for Clang builds.

> [!IMPORTANT]
> If Secure Boot is enabled, configure DKMS MOK signing first so
> `modprobe` can load the module.

### 2. Install or update

For a fresh copy, run all three commands. If you already have the source
version you want, run only the last command from `artitux/kmod`.

```sh
git clone https://github.com/Lumice/artitux.git
cd artitux/kmod
sudo make install-dkms
```

DKMS builds and installs the module. The installer loads it immediately
and creates `/etc/modules-load.d/artitux.conf` to load it at boot.

If the old module is still in use, close all games using it. Reboot or
reload the module with this command.

```sh
sudo modprobe -r artitux_kmod && sudo modprobe artitux_kmod
```

<details>
<summary>How upgrades and recovery work</summary>

An upgrade builds in a private DKMS tree before switching the target kernel. If the build fails, the installer prints the compiler log. If installation or loading fails, it attempts to restore the previous build.

Reinstalling identical sources on a kernel with a working installation reuses its build. If the running module still differs from the installed build, the installer repeats the reload warning.

When another build needs the same package version, the installer assigns a local DKMS revision such as `0.1.4.local1`. DKMS autoinstall can build for a new kernel after an explicit installation succeeds. Kernels that already have this module keep their selected versions until explicitly upgraded.

</details>

### 3. Verify the installation

```sh
~/.local/bin/artitux --check
```

Check that `UMIP` reports `ok`. For VBS 2.0, `XCR0` must also report `ok`.
If `XCR0` shows `info` and asks for `--sysroot`, follow the
[AVX-512 setup guide](../docs/vbs-2.0.md#systems-built-for-avx-512-cachyos-znver4-and-v4)
and check again.

A successful check can omit the module name, for example when your CPU
already has the required settings or Artitux uses a sysroot.
You can also read the module status with `cat /dev/artitux`.

## Uninstall

Close any running games using Artitux, then from `artitux/kmod`:

```sh
sudo make uninstall-dkms
```

## Build & test locally (optional)

Skip these tests for a normal DKMS installation. Run the commands from
`artitux/kmod`, or add `-C kmod` when running Make from the repository root.

### Build without installing

```sh
make all
```

This creates `artitux_kmod.ko` in the current directory.

### Test in a disposable guest

You need kernel headers, `cpio`, `gzip`, `qemu-system-x86_64`, GCC with static and
32-bit build support, and a readable `/boot/vmlinuz-$(uname -r)` image.
The full suite also requires access to `/dev/kvm`.

```sh
make vm-test
```

The full suite needs a host that exposes UMIP and AVX-512 to the guest.
If the guest lacks UMIP and the other checks pass, expect
`XCR0 PASSED, UMIP SKIPPED`. A missing hook still fails the test when
the guest has UMIP.

<details>
<summary>What the full KVM suite tests</summary>

The guest (`-cpu host -smp 4`) checks UMIP, `XCR0 = 0x7`, 64-bit and ia32
signals and sigreturn, `ptrace`, threads and forks, concurrent AVX-512 and
PKRU use, and module unload and reload. It also checks that interrupt-context
FPU use preserves both restricted and unrestricted CPU states.

</details>

### Test UMIP only

This separate test uses QEMU software emulation and works even on hosts
without UMIP. It skips the rest of the KVM suite.

```sh
ARTITUX_VM_MODE=umip make vm-test
```

### Checking a new kernel

1. Run `~/.local/bin/artitux --check` after upgrading. The launcher compares counters
   before and after exercising the XCR0 path. It labels unchanged misses as history.
2. If either counter below is nonzero, report your kernel version and both
   values. They cover the lifetime of the loaded module.
3. If KVM is available, run `make vm-test` to check a fresh boot.

Read both counters in `/sys/module/artitux_kmod/parameters/`.

| Counter | What a nonzero value means |
| --- | --- |
| `unhandled_returns` | A restore was still pending at the next task switch or return to userspace. |
| `switch_fpu_missed` | A probe missed an event. |

Compiler changes can affect how the kernel restores FPU state even when its
API stays the same. The module watches `switch_fpu_return` and
`fpregs_restore_userregs` when available. It uses the first matching call
after the kernel signals a pending restore on return to userspace. This
avoids counting nested calls or restores during a fork as a second return.

## How it works

- Exposes `/dev/artitux` (mode `0666`) with both `ioctl` ([artitux_kmod.h](artitux_kmod.h)) and text `read`/`write` interfaces.
- Policies are armed on the calling task before `exec` and inherited across `fork`, threads, and `exec`:
  - `umip` (`ARTITUX_FLAG_UMIP`): writes `umip_dummy_limit` (`0x007F`) for `SGDT` and `umip_idt_limit` (`0x0FFF`) for `SIDT` under UMIP while keeping full AVX-512.
  - `xcr0` (`ARTITUX_FLAG_XCR0_7`): switches userspace `XCR0` to `0x7` lazily on the kernel FPU lifecycle (`sched_switch`, `kernel_fpu_begin_mask`, `XSAVE`/`XRSTOR` paths, FPU return probes, and `user_return_notifier`).
- Unloads cleanly (`modprobe -r artitux_kmod`) once no tracked processes remain.

## Interface & parameters

- Read status: `cat /dev/artitux`
- Arm before `exec`: `echo "umip" >/dev/artitux` or `echo "umip xcr0" >/dev/artitux`
- `umip_global=0|1` (default `0`): apply the UMIP `SGDT`/`SIDT` fixup systemwide instead of per-process.
- `umip_dummy_limit=0x007f`: 16-bit GDT limit written for `SGDT`.
- `umip_idt_limit=0x0fff`: 16-bit IDT limit written for `SIDT`.
- Read-only counters under `/sys/module/artitux_kmod/parameters/`: `host_xcr0`, `tracked_tasks`, `active_xcr0_tasks`, `policy_failures`, `xcr0_switches`, `umip_fixups`, `switch_fpu_missed`, `unhandled_returns`.

A nonzero `policy_failures` count means the module could not allocate a policy for a new task. Check for memory pressure if a game fails to start.
