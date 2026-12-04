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

  `make vm-test` boots a disposable guest (`-cpu host -smp 4`) to verify UMIP, `XCR0 = 0x7`, 64-bit and ia32 signals/sigreturn, `ptrace`, threads/forks, concurrent AVX-512/PKRU, and module unload/reload.

## How it works

- Exposes `/dev/artitux` (mode `0666`) with both `ioctl` ([artitux_kmod.h](artitux_kmod.h)) and text `read`/`write` interfaces.
- Policies are armed on the calling task before `exec` and inherited across `fork`, threads, and `exec`:
  - `umip` (`ARTITUX_FLAG_UMIP`): writes `umip_dummy_limit` (`0x007F`) for `SGDT` and `umip_idt_limit` (`0x0FFF`) for `SIDT` under UMIP while keeping full AVX-512.
  - `xcr0` (`ARTITUX_FLAG_XCR0_7`): switches userspace `XCR0` to `0x7` lazily on the kernel FPU lifecycle (`sched_switch`, `kernel_fpu_begin_mask`, `XSAVE`/`XRSTOR` paths, `switch_fpu_return`, and `user_return_notifier`).
- Unloads cleanly (`modprobe -r artitux_kmod`) once no tracked processes remain.

## Interface & parameters

- Read status: `cat /dev/artitux`
- Arm before `exec`: `echo "umip" >/dev/artitux` or `echo "umip xcr0" >/dev/artitux`
- `umip_global=0|1` (default `0`): apply the UMIP `SGDT`/`SIDT` fixup systemwide instead of per-process.
- `umip_dummy_limit=0x007f`: 16-bit GDT limit written for `SGDT`.
- `umip_idt_limit=0x0fff`: 16-bit IDT limit written for `SIDT`.
- Read-only counters under `/sys/module/artitux_kmod/parameters/`: `host_xcr0`, `tracked_tasks`, `active_xcr0_tasks`, `xcr0_switches`, `umip_fixups`, `switch_fpu_missed`.
