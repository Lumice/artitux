# artitux_kmod

Per-process `XCR0 = 0x7` and UMIP (`SGDT`/`SIDT` limit) DKMS kernel module for Artitux.

> [!NOTE]
> `artitux_kmod` is optional. VBS 2.0 releases such as Rayman Origins Enhanced
> Edition need `XCR0 = 0x7`, which this module (or a `clearcpuid` kernel
> parameter) provides. VBS 1.9 games only need it if you want per-process UMIP
> handling instead of `umip_patch`.

## Install

Requires `dkms`, `make`, your kernel's compiler (`gcc`, or `clang`/`llvm` on Clang-built kernels), and the kernel headers for your running kernel (`uname -r`).

```sh
git clone https://github.com/Lumice/artitux.git
cd artitux/kmod
sudo make install-dkms
```

`sudo make install-dkms` builds and installs the module via DKMS (for both first-time installs and upgrades), enables autoloading at boot (`/etc/modules-load.d/artitux.conf`), and loads `artitux_kmod` right away. If Secure Boot is enabled, DKMS MOK signing must be configured so `modprobe` can load the module.

An upgrade builds in a private DKMS tree before switching the target kernel. If the build fails, the installer prints the compiler log. If installation or loading fails, it attempts to restore the previous build. A running game can hold the old module open. In that case, reload the module after closing the game or reboot.

Reinstalling identical sources on a kernel with a working installation reuses its build. If the running module still differs from the installed build, the installer repeats the reload warning. When another build needs the same package version, the installer assigns a local DKMS revision such as `0.1.4.local1`. DKMS autoinstall can build for a new kernel after an explicit installation succeeds. Kernels that already have this module keep their selected versions until explicitly upgraded.

Verify that it is active:

```sh
~/.local/bin/artitux --check
```

Both `UMIP` and `XCR0` should report `ok` via `artitux_kmod` (or check `cat /dev/artitux` directly).

## Uninstall

Close any running games using Artitux, then from `artitux/kmod`:

```sh
sudo make uninstall-dkms
```

## Build & test locally (optional)

You do not need these steps to install via DKMS. From `artitux/kmod` (or add `-C kmod` from the repo root):

- Build `artitux_kmod.ko` in place without installing:

  ```sh
  make all
  ```

- Run the QEMU/KVM self-test against `/boot/vmlinuz-$(uname -r)` (requires `qemu-system-x86_64`, `/dev/kvm`, static and 32-bit `gcc`, and a readable kernel image):

  ```sh
  make vm-test
  ```

  The VM also checks that interrupt-context FPU use preserves the restricted and unrestricted CPU states. Run `ARTITUX_VM_MODE=umip make vm-test` for a separate UMIP test with QEMU software emulation, including on hosts without UMIP.

  The full suite requires a host that exposes UMIP and AVX-512 to the guest. If the guest CPU lacks UMIP, the test reports `XCR0 PASSED, UMIP SKIPPED` when the remaining checks pass. A missing hook on a guest with UMIP still fails the test. `make vm-test` boots a disposable guest (`-cpu host -smp 4`) to verify UMIP, `XCR0 = 0x7`, 64-bit and ia32 signals/sigreturn, `ptrace`, threads/forks, concurrent AVX-512/PKRU, and module unload/reload.

### Checking a new kernel

The compiler can change how a kernel restores FPU state without changing the
kernel API. The module watches both `switch_fpu_return` and
`fpregs_restore_userregs` when available. It uses the first matching call
after the kernel signals a pending restore on return to userspace. This also
avoids treating a nested call or a restore during a fork as a second return.

After a kernel upgrade, run `artitux --check`. The updated launcher checks
the module's counters before and after exercising the XCR0 path.
Unchanged previous misses appear as history. A nonzero
`unhandled_returns` means a pending restore was still outstanding at the next
task switch or user return. A nonzero `switch_fpu_missed` means a probe missed
an event. Both counters cover the lifetime of the loaded module. If either
is nonzero, report the kernel version and both values. Run `make vm-test`
where KVM is available to verify the behavior on a fresh boot.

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
