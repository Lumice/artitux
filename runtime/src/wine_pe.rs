//! Track the two Wine PE files by device and inode. Publish each match
//! before Wine loads the DLL and recheck the original bytes in its private
//! mappings. The Wine loader and ARTITUX_WINE_FIXES gates live in wine_stack.

use core::ffi::{c_int, c_void};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::wine_stack::{FileView, PATH_CAPACITY};

use artitux::wine_pe::{Branch, find_cache_branch, find_version_branch};

struct Target {
    armed: AtomicBool,
    device: AtomicU64,
    inode: AtomicU64,
    offset: AtomicU64,
    original: AtomicU64,
    replacement: AtomicU64,
    #[cfg(feature = "debug")]
    logged: AtomicBool,
}

impl Target {
    const fn new() -> Self {
        Self {
            armed: AtomicBool::new(false),
            device: AtomicU64::new(0),
            inode: AtomicU64::new(0),
            offset: AtomicU64::new(0),
            original: AtomicU64::new(0),
            replacement: AtomicU64::new(0),
            #[cfg(feature = "debug")]
            logged: AtomicBool::new(false),
        }
    }
}

static UNWIND: Target = Target::new();
static VERSION: Target = Target::new();

const UNIX_NTDLL: &[u8] = b"/x86_64-unix/ntdll.so";
const WINDOWS_NTDLL: &[u8] = b"/x86_64-windows/ntdll.dll";
const LENGTH: usize = 6;
const MAP_TYPE: c_int = 0x0f;

fn pack(bytes: [u8; LENGTH]) -> u64 {
    let mut wide = [0u8; 8];
    wide[..LENGTH].copy_from_slice(&bytes);
    u64::from_le_bytes(wide)
}

fn unpack(value: u64) -> [u8; LENGTH] {
    let mut bytes = [0u8; LENGTH];
    bytes.copy_from_slice(&value.to_le_bytes()[..LENGTH]);
    bytes
}

/// `ntdll_so` is the NUL-terminated path of the loaded `ntdll.so`.
pub(crate) unsafe fn arm(ntdll_so: &[u8; PATH_CAPACITY]) {
    let length = ntdll_so.iter().position(|&byte| byte == 0).unwrap_or(0);
    let Some(directory) = ntdll_so[..length].strip_suffix(UNIX_NTDLL) else {
        return;
    };
    arm_file(directory, WINDOWS_NTDLL, &UNWIND, find_cache_branch);
    let mut args = [0u8; PATH_CAPACITY];
    let fd = unsafe {
        libc::open(
            c"/proc/self/cmdline".as_ptr(),
            libc::O_RDONLY | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return;
    }
    let n = unsafe { libc::read(fd, args.as_mut_ptr().cast(), args.len()) };
    unsafe { libc::close(fd) };
    if let Ok(n) = usize::try_from(n)
        && artitux::wine_pe::is_rayman(&args[..n])
    {
        arm_file(
            directory,
            b"/x86_64-windows/kernelbase.dll",
            &VERSION,
            find_version_branch,
        );
    }
}

fn arm_file(directory: &[u8], dll: &[u8], target: &Target, locate: fn(&[u8]) -> Option<Branch>) {
    let mut path = [0u8; PATH_CAPACITY];
    if directory.len() + dll.len() >= PATH_CAPACITY {
        return;
    }
    path[..directory.len()].copy_from_slice(directory);
    path[directory.len()..directory.len() + dll.len()].copy_from_slice(dll);
    let Some(file) = (unsafe { FileView::open(&path) }) else {
        return;
    };
    let Some(branch) = locate(file.bytes()) else {
        return;
    };
    target.device.store(file.device, Ordering::Relaxed);
    target.inode.store(file.inode, Ordering::Relaxed);
    target.offset.store(branch.file_offset, Ordering::Relaxed);
    target
        .original
        .store(pack(branch.original), Ordering::Relaxed);
    target
        .replacement
        .store(pack(branch.replacement), Ordering::Relaxed);
    target.armed.store(true, Ordering::Release);
}

/// Called by the `mmap` interposer for every successful mapping.
pub(crate) fn note_mapping(
    address: *mut c_void,
    length: usize,
    prot: c_int,
    flags: c_int,
    fd: c_int,
    offset: libc::off_t,
) {
    if fd < 0 || flags & libc::MAP_ANONYMOUS != 0 || flags & MAP_TYPE != libc::MAP_PRIVATE {
        return;
    }
    let Ok(start) = u64::try_from(offset) else {
        return;
    };
    let covers = |target: &&Target| {
        target.armed.load(Ordering::Acquire)
            && target
                .offset
                .load(Ordering::Relaxed)
                .checked_sub(start)
                .is_some_and(|within| length >= LENGTH && within <= (length - LENGTH) as u64)
    };
    let mut candidates = [&UNWIND, &VERSION].into_iter().filter(covers).peekable();
    if candidates.peek().is_none() {
        return;
    }
    let _errno = crate::errno::Errno::save();
    let mut status = core::mem::MaybeUninit::<libc::stat>::uninit();
    if unsafe { libc::syscall(libc::SYS_fstat, fd as libc::c_long, status.as_mut_ptr()) } != 0 {
        return;
    }
    let status = unsafe { status.assume_init() };
    let Some(target) = candidates.find(|t| {
        status.st_dev == t.device.load(Ordering::Relaxed)
            && status.st_ino == t.inode.load(Ordering::Relaxed)
    }) else {
        return;
    };
    let branch = Branch {
        file_offset: target.offset.load(Ordering::Relaxed),
        original: unpack(target.original.load(Ordering::Relaxed)),
        replacement: unpack(target.replacement.load(Ordering::Relaxed)),
    };
    let within = (branch.file_offset - start) as usize;
    if unsafe { rewrite(address as usize + within, prot, &branch) } {
        #[cfg(feature = "debug")]
        if !target.logged.swap(true, Ordering::Relaxed) {
            let message = if core::ptr::eq(target, &VERSION) {
                c"Wine built-in DLL version lookup restored"
            } else {
                c"Wine unwind cache bypassed"
            };
            unsafe { crate::debug::debug_log(message.as_ptr()) };
        }
    }
}

/// Rewrite the branch at `target` in a mapping created with `prot`, and put
/// that protection back. Leaves bytes it does not recognise unchanged.
unsafe fn rewrite(target: usize, prot: c_int, branch: &Branch) -> bool {
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    let Ok(page_size) = usize::try_from(page_size) else {
        return false;
    };
    let page = target & !(page_size - 1);
    let span = target + LENGTH - page;
    let protect = |protection: c_int| unsafe {
        libc::syscall(libc::SYS_mprotect, page, span, protection as libc::c_long) == 0
    };
    let access = libc::PROT_READ | libc::PROT_WRITE;
    let opened = prot & access != access;
    if opened && !protect(prot | access) {
        return false;
    }
    let bytes = target as *mut [u8; LENGTH];
    // SAFETY: the mapping covers these bytes and is readable and writable.
    let current = unsafe { bytes.read_unaligned() };
    let rewritten = current == branch.original;
    if rewritten {
        // SAFETY: as above; the mapping is private, so the file is unchanged.
        unsafe { bytes.write_unaligned(branch.replacement) };
    }
    if opened {
        protect(prot);
    }
    rewritten
}
