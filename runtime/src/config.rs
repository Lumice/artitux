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

/// The launcher interface consumes this colon-separated list before it
/// execs the service. The service itself must be identified by its argv.
fn proton_service_requested(value: &[u8]) -> bool {
    value.split(|&b| b == b':').any(|tool| tool == b"proton")
}

/// A pending request applies at the *next* exec. A pressure-vessel helper
/// may run twice, once before Proton and once just before Wine. Only the
/// latter should queue the request. Older runtimes can omit the first one.
///
/// SAFETY: argv must be the argument vector supplied by glibc to the constructor.
unsafe fn defer_xcr0(argc: c_int, argv: *const *const c_char, service: bool) -> bool {
    if argc < 2 || argv.is_null() {
        return false;
    }
    let arg = |index: usize| {
        if index >= argc as usize {
            return &[][..];
        }
        // SAFETY: the index is in the constructor's argument vector.
        let ptr = unsafe { *argv.add(index) };
        if ptr.is_null() {
            return &[][..];
        }
        unsafe { CStr::from_ptr(ptr) }.to_bytes()
    };
    let name = |i| arg(i).rsplit(|&b| b == b'/').next().unwrap_or_default();
    // umu can put its shell shim between the runtime helper and Proton.
    // Both execs must defer. Once active, the policy survives later execs.
    let umu_proton = |i| name(i) == b"umu-shim" && name(i + 1) == b"proton";
    let python = |exe: &[u8]| {
        exe == b"python3"
            || exe
                .strip_prefix(b"python3.")
                .is_some_and(|minor| !minor.is_empty() && minor.iter().all(u8::is_ascii_digit))
    };
    let proton_script = |i| {
        let mut script = i;
        while matches!(arg(script), b"-E" | b"-s" | b"-I" | b"-B" | b"-u") {
            script += 1;
        }
        if arg(script) == b"--" {
            script += 1;
        }
        name(script) == b"proton"
    };
    match name(0) {
        b"sh" | b"dash" | b"bash" => umu_proton(1),
        b"env" => {
            let i = if arg(1) == b"--" { 2 } else { 1 };
            python(name(i)) && proton_script(i + 1)
        }
        b"x86_64-linux-gnu-exec" => {
            arg(1) == b"--compatible-rlimit"
                && arg(2) == b"--"
                && (name(3) == b"proton" || umu_proton(3))
        }
        b"steam-runtime-launcher-interface-0" => service && arg(1) == b"proton",
        b"x86_64-linux-gnu-srt-launcher-service" | b"steam-runtime-launcher-service" => {
            arg(1) == b"--exec-fallback"
                && (2..argc as usize)
                    .find(|&i| arg(i) == b"--")
                    .is_some_and(|i| {
                        matches!(
                            name(i + 1),
                            b"wine-preloader" | b"wine64-preloader" | b"wine" | b"wine64"
                        )
                    })
        }
        // Without a service, keep the direct Proton -> Wine path working.
        exe => service && python(exe) && proton_script(1),
    }
}

/// The module keeps XCR0 requests pending until exec, including across fork.
unsafe fn arm_late_xcr0(argc: c_int, argv: *const *const c_char) {
    if !env_flag_set(c"ARTITUX_XCR0_LATE") {
        return;
    }
    let _errno = crate::errno::Errno::save();
    if unsafe { libc::access(c"/run/pressure-vessel".as_ptr(), libc::F_OK) } != 0 {
        return;
    }
    #[cfg(feature = "debug")]
    if crate::debug::debug_enabled() != 0 {
        // This runs before the CPUID fault handler is installed. OSXSAVE
        // indicates that XGETBV is available to read XCR0.
        if core::arch::x86_64::__cpuid(1).ecx & (1 << 27) != 0 {
            let mut path = [0u8; 512];
            let n = unsafe {
                libc::readlink(
                    c"/proc/self/exe".as_ptr(),
                    path.as_mut_ptr().cast(),
                    path.len(),
                )
            };
            let name = usize::try_from(n)
                .ok()
                .and_then(|n| path.get(..n))
                .and_then(|p| p.rsplit(|&b| b == b'/').next());
            let prefix = match name {
                Some(b"x86_64-linux-gnu-exec") => c"sysroot: exec helper XCR0=",
                Some(
                    b"x86_64-linux-gnu-srt-launcher-service" | b"steam-runtime-launcher-service",
                ) => c"sysroot: launcher service XCR0=",
                Some(b"wine-preloader" | b"wine64-preloader" | b"wine" | b"wine64") => {
                    c"sysroot: Wine XCR0="
                }
                Some(n) if n.starts_with(b"python") => c"sysroot: Python XCR0=",
                _ => c"sysroot: process XCR0=",
            };
            unsafe { crate::debug::debug_log_hex(prefix.as_ptr(), core::arch::x86_64::_xgetbv(0)) };
        }
    }
    let tools = unsafe { libc::getenv(c"STEAM_COMPAT_LAUNCHER_SERVICE".as_ptr()) };
    let service =
        !tools.is_null() && proton_service_requested(unsafe { CStr::from_ptr(tools) }.to_bytes());
    if unsafe { defer_xcr0(argc, argv, service) } {
        #[cfg(feature = "debug")]
        unsafe {
            crate::debug::debug_log(c"sysroot: deferring XCR0 through Proton launcher".as_ptr())
        };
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

    fn defer<const N: usize>(args: &[&CStr; N], service: bool) -> bool {
        let argv = args.map(CStr::as_ptr);
        unsafe { defer_xcr0(args.len() as c_int, argv.as_ptr(), service) }
    }

    #[test]
    fn defer_proton_but_arm_the_wine_exec() {
        let helper = c"/run/pressure-vessel/x86_64-linux-gnu-exec";
        let proton = c"/Proton-GE Latest/proton";
        let wine = c"/ge/files/lib/wine/x86_64-unix/wine-preloader";
        for service in [false, true] {
            assert!(defer(
                &[
                    helper,
                    c"--compatible-rlimit",
                    c"--",
                    proton,
                    c"waitforexitandrun"
                ],
                service
            ));
            assert!(defer(
                &[c"/usr/bin/env", c"python3", proton, c"waitforexitandrun"],
                service
            ));
            assert!(!defer(
                &[helper, c"--compatible-rlimit", c"--", wine],
                service
            ));
            assert_eq!(
                defer(
                    &[c"/usr/bin/python3.13", proton, c"waitforexitandrun"],
                    service
                ),
                service
            );
            assert_eq!(
                defer(
                    &[c"steam-runtime-launcher-interface-0", c"proton", wine],
                    service
                ),
                service
            );
        }
    }

    #[test]
    fn defer_both_umu_shim_execs_only_when_launching_proton() {
        let shim = c"/home/test/.local/share/umu/umu-shim";
        let proton = c"/Proton-GE Latest/proton";
        let helper = c"/usr/lib/pressure-vessel/from-host/libexec/steam-runtime-tools-0/x86_64-linux-gnu-exec";
        for service in [false, true] {
            assert!(defer(
                &[
                    helper,
                    c"--compatible-rlimit",
                    c"--",
                    shim,
                    proton,
                    c"waitforexitandrun"
                ],
                service
            ));
            assert!(defer(
                &[c"/bin/sh", shim, proton, c"waitforexitandrun"],
                service
            ));
            assert!(defer(&[c"/usr/bin/dash", shim, proton], service));
            assert!(!defer(
                &[helper, c"--compatible-rlimit", c"--", shim, c"/bin/wine"],
                service
            ));
            assert!(!defer(&[c"/bin/sh", shim, c"/bin/wine", proton], service));
            assert!(!defer(&[c"/bin/sh", c"/other-shim", proton], service));
            assert!(!defer(&[c"/bin/sh", shim], service));
        }
    }

    #[test]
    fn launcher_service_consumes_the_environment_selection() {
        assert!(proton_service_requested(b"other:proton"));
        assert!(!proton_service_requested(b"proton-helper"));
        let launcher = c"/run/pressure-vessel/x86_64-linux-gnu-srt-launcher-service";
        assert!(defer(
            &[
                launcher,
                c"--exec-fallback",
                c"--inside-app",
                c"--session",
                c"--",
                c"/bin/wine-preloader",
                c"/bin/wine"
            ],
            false
        ));
        assert!(!defer(
            &[launcher, c"--exec-fallback", c"--", c"other", c"wine"],
            false
        ));
        assert!(!defer(&[launcher, c"--exec-fallback", c"--"], false));
    }

    #[test]
    fn unrelated_arguments_do_not_defer() {
        assert!(!defer(&[c"env", c"python3", c"/other/proton-helper"], true));
        assert!(!defer(&[c"env", c"wine", c"proton"], true));
        assert!(!defer(&[c"env", c"python3"], true));
        assert!(defer(&[c"env", c"python3.13", c"proton"], true));
        assert!(defer(
            &[c"env", c"--", c"python3.13", c"-E", c"proton"],
            false
        ));
        assert!(defer(&[c"python3.13", c"-E", c"proton"], true));
        assert!(!defer(&[c"env", c"python3.13", c"-c", c"proton"], true));
        assert!(!defer(&[c"python3.fake", c"proton"], true));
    }
}
