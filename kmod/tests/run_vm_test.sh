#!/usr/bin/env bash
set -euo pipefail

KO="${1:-$(cd "$(dirname "$0")/.." && pwd)/artitux_kmod.ko}"
KREL="${KREL:-$(uname -r)}"
KERNEL="${KERNEL:-/boot/vmlinuz-${KREL}}"
TEST_DIR="$(cd "$(dirname "$0")" && pwd)"

if [ ! -r "$KO" ]; then
    echo "Module not found: $KO" >&2
    exit 1
fi
if [ ! -r "$KERNEL" ]; then
    echo "Kernel image not readable: $KERNEL" >&2
    exit 1
fi
mode=${ARTITUX_VM_MODE:-kvm}
accel=(-enable-kvm -cpu host -smp 4)
extra=
result='(ALL PASSED|XCR0 PASSED, UMIP SKIPPED)'
if [[ $mode == umip ]]; then
    accel=(-accel tcg -cpu max -smp 2)
    extra='-- --umip-only'
    result='UMIP PASSED'
fi
if ! command -v qemu-system-x86_64 >/dev/null 2>&1 || [[ $mode != umip && ! -w /dev/kvm ]]; then
    echo "QEMU or /dev/kvm unavailable" >&2
    exit 1
fi

TMP="$(mktemp -d /tmp/artitux-kmod-vm.XXXXXX)"
trap 'rm -rf "$TMP"' EXIT

mkdir -p "$TMP/root" "$TMP/helper"
cp "$TEST_DIR/irq_fpu.c" "$TMP/helper/"
echo 'obj-m := irq_fpu.o' > "$TMP/helper/Makefile"
make -C "${KDIR:-/lib/modules/$KREL/build}" M="$TMP/helper" modules
cp "$TMP/helper/irq_fpu.ko" "$TMP/root/"
gcc -static -O2 -Wall -Wextra -pthread "$TEST_DIR/vm_test.c" -o "$TMP/root/init"
gcc -m32 -nostdlib -static -fno-pie -no-pie -ffreestanding \
    -fno-stack-protector -fno-asynchronous-unwind-tables \
    -O2 -Wall -Wextra "$TEST_DIR/ia32_sig_test.c" -o "$TMP/root/ia32_sig_test"
cp "$KO" "$TMP/root/artitux_kmod.ko"
chmod +x "$TMP/root/init" "$TMP/root/ia32_sig_test"

(cd "$TMP/root" && find . -print0 | cpio --null -ov --format=newc 2>/dev/null | gzip -1 > "$TMP/initramfs.cpio.gz")

echo "Booting $KERNEL with QEMU ${accel[*]}..."
timeout -k 5 120s qemu-system-x86_64 \
    -nic none "${accel[@]}" \
    -m 512M \
    -display none \
    -monitor none \
    -serial stdio \
    -no-reboot \
    -kernel "$KERNEL" \
    -initrd "$TMP/initramfs.cpio.gz" \
    -append "console=ttyS0,115200 rdinit=/init panic=1 quiet loglevel=4 $extra" </dev/null | tee "$TMP/serial.log"

grep -Eq "VM TEST RESULT: $result" "$TMP/serial.log"
