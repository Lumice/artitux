//! Startup-only runtime option selectors, with no environment reads in traps.
#[cfg(feature = "artifact")]
use core::ffi::{CStr, c_char, c_int};
#[cfg(feature = "artifact")]
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

#[cfg(feature = "artifact")]
static RESOLVER_BRIDGE: AtomicBool = AtomicBool::new(false);

/// `ARTITUX_VBS20`: 1 forces the VBS 2.0 hypervisor's CPU and KUSER view,
/// 0 forces VBS 1.9; unset (or anything else) selects automatically.
#[cfg(feature = "artifact")]
static VBS20: AtomicU8 = AtomicU8::new(VBS20_AUTO);
#[cfg(feature = "artifact")]
const VBS20_AUTO: u8 = 0;
#[cfg(feature = "artifact")]
const VBS20_ON: u8 = 1;
#[cfg(feature = "artifact")]
const VBS20_OFF: u8 = 2;

/// Set when this process's `artifact.dll` contains the VBS 2.0 marker.
#[cfg(feature = "artifact")]
static VBS20_MARKER: AtomicBool = AtomicBool::new(false);

/// `ARTITUX_SYSCALL_LEAK_TRAP=0` turns off the seccomp trap for Windows
/// syscalls that bypass Wine's syscall user dispatch (diagnosis only).
#[cfg(feature = "artifact")]
static SYSCALL_LEAK_TRAP: AtomicBool = AtomicBool::new(true);

#[cfg(feature = "artifact")]
pub(crate) fn syscall_leak_trap_enabled() -> bool {
    SYSCALL_LEAK_TRAP.load(Ordering::Acquire)
}

/// The VBS generation for the registered Artifact release: the override,
/// else what its `artifact.dll` was built for (see
/// `artifact_profile::select_generation`).
#[cfg(feature = "artifact")]
pub(crate) fn artifact_generation() -> artitux::artifact_profile::Generation {
    let forced = match VBS20.load(Ordering::Acquire) {
        VBS20_ON => Some(true),
        VBS20_OFF => Some(false),
        _ => None,
    };
    artitux::artifact_profile::select_generation(forced, VBS20_MARKER.load(Ordering::Acquire))
}

/// Record whether this process's `artifact.dll` contains the VBS 2.0
/// marker. Set once, before Artifact's DllMain runs.
#[cfg(feature = "artifact")]
pub(crate) fn set_artifact_vbs20_marker(found: bool) {
    VBS20_MARKER.store(found, Ordering::Release);
}

#[cfg(feature = "artifact")]
pub(crate) fn resolver_bridge_enabled() -> bool {
    RESOLVER_BRIDGE.load(Ordering::Acquire)
}

#[cfg(feature = "artifact")]
fn env_flag_set(name: &CStr) -> bool {
    let value = unsafe { libc::getenv(name.as_ptr()) };
    !value.is_null() && unsafe { CStr::from_ptr(value) }.to_bytes() == b"1"
}

#[cfg(feature = "artifact")]
fn env_flag_off(name: &CStr) -> bool {
    let value = unsafe { libc::getenv(name.as_ptr()) };
    !value.is_null() && unsafe { CStr::from_ptr(value) }.to_bytes() == b"0"
}

/// Proton's `#!/usr/bin/env python3` adds an exec before the interpreter.
/// A request from env would restrict Python itself. Leave ARTITUX_XCR0_LATE
/// set so Python queues the request for its children instead.
///
/// SAFETY: argv must be the argument vector supplied by glibc to the constructor.
unsafe fn proton_env(argc: c_int, argv: *const *const c_char) -> bool {
    if argc < 3 || argv.is_null() {
        return false;
    }
    let matches = |index: usize, expected: &[u8]| {
        // SAFETY: only the first three arguments are inspected.
        let arg = unsafe { *argv.add(index) };
        !arg.is_null()
            && unsafe { CStr::from_ptr(arg) }
                .to_bytes()
                .rsplit(|&b| b == b'/')
                .next()
                == Some(expected)
    };
    matches(0, b"env") && matches(1, b"python3") && matches(2, b"proton")
}

/// The module keeps XCR0 requests pending until exec, including across fork.
unsafe fn arm_late_xcr0(argc: c_int, argv: *const *const c_char) {
    if !env_flag_set(c"ARTITUX_XCR0_LATE") {
        return;
    }
    let _errno = crate::errno::Errno::save();
    if unsafe { libc::access(c"/run/pressure-vessel".as_ptr(), libc::F_OK) } != 0
        || unsafe { proton_env(argc, argv) }
    {
        return;
    }
    if let Err(_error) = request_xcr0(c"/dev/artitux") {
        #[cfg(feature = "debug")]
        unsafe {
            crate::debug::debug_log_dec(
                c"deferred XCR0 request failed, errno=".as_ptr(),
                _error as u64,
            );
        }
    }
}

fn request_xcr0(device: &CStr) -> Result<(), c_int> {
    let fd = unsafe { libc::open(device.as_ptr(), libc::O_WRONLY | libc::O_CLOEXEC) };
    if fd < 0 {
        return Err(unsafe { *libc::__errno_location() });
    }
    let result = match unsafe { libc::write(fd, b"xcr0".as_ptr().cast(), 4) } {
        4 => Ok(()),
        -1 => Err(unsafe { *libc::__errno_location() }),
        _ => Err(libc::EIO),
    };
    unsafe { libc::close(fd) };
    result
}

#[unsafe(no_mangle)]
unsafe extern "C" fn artitux_setup_config(
    argc: c_int,
    argv: *const *const c_char,
    _envp: *const *const c_char,
) {
    unsafe { arm_late_xcr0(argc, argv) };
    #[cfg(feature = "artifact")]
    {
        // Artifact builds need the resolver bridge; the launcher sets only
        // LD_PRELOAD. "0" remains an explicit opt-out for diagnosis.
        RESOLVER_BRIDGE.store(!env_flag_off(c"ARTITUX_RESOLVER_BRIDGE"), Ordering::Release);
        VBS20.store(
            if env_flag_set(c"ARTITUX_VBS20") {
                VBS20_ON
            } else if env_flag_off(c"ARTITUX_VBS20") {
                VBS20_OFF
            } else {
                VBS20_AUTO
            },
            Ordering::Release,
        );
        SYSCALL_LEAK_TRAP.store(
            !env_flag_off(c"ARTITUX_SYSCALL_LEAK_TRAP"),
            Ordering::Release,
        );
    }
}

#[used]
#[unsafe(link_section = ".init_array.00202")]
static INITIALIZE: unsafe extern "C" fn(c_int, *const *const c_char, *const *const c_char) =
    artitux_setup_config;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deferred_request_reports_open_and_write_errors() {
        assert_eq!(request_xcr0(c"/dev/null"), Ok(()));
        assert_eq!(request_xcr0(c"/dev/null/missing"), Err(libc::ENOTDIR));
        assert_eq!(request_xcr0(c"/dev/full"), Err(libc::ENOSPC));
    }

    fn defer<const N: usize>(args: &[&CStr; N]) -> bool {
        let argv = args.map(CStr::as_ptr);
        unsafe { proton_env(args.len() as c_int, argv.as_ptr()) }
    }

    #[test]
    fn defer_only_for_protons_env_interpreter() {
        assert!(defer(&[
            c"/usr/bin/env",
            c"python3",
            c"/Proton-GE Latest/proton",
            c"waitforexitandrun"
        ]));
        assert!(!defer(&[c"python3", c"/ge/proton", c"waitforexitandrun"]));
        assert!(!defer(&[c"env", c"python3", c"/other/proton-helper"]));
        assert!(!defer(&[c"env", c"wine", c"proton"]));
        assert!(!defer(&[c"env", c"python3"]));
    }
}
