//! Zeroes the 64-bit thread-stack floor that newer Valve Wine builds add to
//! `ntdll.so` (see `artitux::wine_stack`), so Wine places thread stacks,
//! including the main thread's, where builds before GE-Proton11-17 did, and
//! arms `wine_pe` for the same Wine build.
//!
//! The Wine loader `dlopen`s `ntdll.so` and calls `__wine_main`, whose
//! `virtual_init` maps memory through the interposed `mmap` before
//! `start_main_thread` allocates the first stack. `pe_stub_layout`'s `mmap`
//! calls [`note_mapping`], which looks for `ntdll.so` once per call until it
//! is loaded and then patches it once. Only Wine loader processes are
//! watched. `ARTITUX_WINE_FIXES=0` turns off both Wine fixes.

use core::ffi::{CStr, c_int, c_void};
use core::sync::atomic::{AtomicU8, Ordering};

const UNKNOWN: u8 = 0;
const WATCHING: u8 = 1;
const PATCHING: u8 = 2;
const DONE: u8 = 3;

static STATE: AtomicU8 = AtomicU8::new(UNKNOWN);

pub(crate) const PATH_CAPACITY: usize = 4096;

struct Ntdll {
    base: usize,
    path: [u8; PATH_CAPACITY],
}

pub(crate) fn note_mapping() {
    let state = STATE.load(Ordering::Acquire);
    if state == DONE || state == PATCHING {
        return;
    }
    let _errno = crate::errno::Errno::save();
    if state == UNKNOWN {
        let next = if watch_this_process() { WATCHING } else { DONE };
        let _ = STATE.compare_exchange(UNKNOWN, next, Ordering::AcqRel, Ordering::Acquire);
        if next == DONE {
            return;
        }
    }
    let mut ntdll = Ntdll {
        base: 0,
        path: [0; PATH_CAPACITY],
    };
    unsafe {
        libc::dl_iterate_phdr(
            Some(record_ntdll),
            (&mut ntdll as *mut Ntdll).cast::<c_void>(),
        )
    };
    if ntdll.base == 0
        || STATE
            .compare_exchange(WATCHING, PATCHING, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
    {
        return;
    }
    let outcome = unsafe { patch(&ntdll) };
    STATE.store(DONE, Ordering::Release);
    unsafe { crate::wine_pe::arm(&ntdll.path) };
    #[cfg(feature = "debug")]
    unsafe {
        crate::debug::debug_log(match outcome {
            Outcome::Patched => c"Wine thread stack floor removed".as_ptr(),
            Outcome::Absent => c"Wine thread stack floor not present".as_ptr(),
            Outcome::Failed => c"Wine thread stack floor could not be removed".as_ptr(),
        });
    }
    #[cfg(not(feature = "debug"))]
    let _ = outcome;
}

fn watch_this_process() -> bool {
    let opt_out = unsafe { libc::getenv(c"ARTITUX_WINE_FIXES".as_ptr()) };
    if !opt_out.is_null() && unsafe { CStr::from_ptr(opt_out) }.to_bytes() == b"0" {
        return false;
    }
    let mut path = [0u8; PATH_CAPACITY];
    let length = unsafe {
        libc::readlink(
            c"/proc/self/exe".as_ptr(),
            path.as_mut_ptr().cast(),
            path.len(),
        )
    };
    let Ok(length) = usize::try_from(length) else {
        return false;
    };
    let path = &path[..length.min(path.len())];
    let name = path.rsplit(|&byte| byte == b'/').next().unwrap_or(path);
    matches!(
        name,
        b"wine" | b"wine64" | b"wine-preloader" | b"wine64-preloader"
    )
}

unsafe extern "C" fn record_ntdll(
    info: *mut libc::dl_phdr_info,
    _size: usize,
    data: *mut c_void,
) -> c_int {
    let info = unsafe { &*info };
    if info.dlpi_name.is_null() {
        return 0;
    }
    let name = unsafe { CStr::from_ptr(info.dlpi_name) }.to_bytes();
    if !name.ends_with(b"/ntdll.so") || name.len() >= PATH_CAPACITY {
        return 0;
    }
    let ntdll = unsafe { &mut *data.cast::<Ntdll>() };
    ntdll.base = info.dlpi_addr as usize;
    ntdll.path[..name.len()].copy_from_slice(name);
    1
}

enum Outcome {
    Patched,
    Absent,
    Failed,
}

/// A read-only private view of a file, mapped through the raw syscall so the
/// interposed `mmap` (and these watchers) do not see it.
pub(crate) struct FileView {
    pub(crate) bytes: *const u8,
    pub(crate) size: usize,
    pub(crate) device: u64,
    pub(crate) inode: u64,
}

impl FileView {
    /// `path` is NUL-terminated.
    pub(crate) unsafe fn open(path: &[u8; PATH_CAPACITY]) -> Option<Self> {
        let fd = unsafe { libc::open(path.as_ptr().cast(), libc::O_RDONLY | libc::O_CLOEXEC) };
        if fd < 0 {
            return None;
        }
        let mut status = core::mem::MaybeUninit::<libc::stat>::uninit();
        let status = (unsafe { libc::fstat(fd, status.as_mut_ptr()) } == 0)
            .then(|| unsafe { status.assume_init() });
        let size = status.map_or(0, |status| usize::try_from(status.st_size).unwrap_or(0));
        let address = if size == 0 {
            libc::MAP_FAILED
        } else {
            unsafe {
                libc::syscall(
                    libc::SYS_mmap,
                    0usize,
                    size,
                    libc::PROT_READ as libc::c_long,
                    libc::MAP_PRIVATE as libc::c_long,
                    fd as libc::c_long,
                    0 as libc::c_long,
                ) as *mut c_void
            }
        };
        unsafe { libc::close(fd) };
        let status = status?;
        (address != libc::MAP_FAILED).then(|| Self {
            bytes: address.cast::<u8>().cast_const(),
            size,
            device: status.st_dev,
            inode: status.st_ino,
        })
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        // SAFETY: `open` mapped `size` readable bytes, unmapped only on drop.
        unsafe { core::slice::from_raw_parts(self.bytes, self.size) }
    }
}

impl Drop for FileView {
    fn drop(&mut self) {
        unsafe { libc::syscall(libc::SYS_munmap, self.bytes, self.size) };
    }
}

unsafe fn patch(ntdll: &Ntdll) -> Outcome {
    let Some(file) = (unsafe { FileView::open(&ntdll.path) }) else {
        return Outcome::Failed;
    };
    let symbols = artitux::wine_stack::find_symbols(file.bytes());
    drop(file);
    let Some(symbols) = symbols else {
        return Outcome::Absent;
    };
    let init = symbols.init_thread_stack;
    let (Ok(offset), Ok(length)) = (usize::try_from(init.address), usize::try_from(init.size))
    else {
        return Outcome::Absent;
    };
    let code_start = ntdll.base.wrapping_add(offset);
    // SAFETY: the symbol table describes this loaded image's text.
    let code = unsafe { core::slice::from_raw_parts(code_start as *const u8, length) };
    let Some(floor) = artitux::wine_stack::find_floor(
        code,
        init.address,
        symbols.virtual_alloc_thread_stack.address,
    ) else {
        return Outcome::Absent;
    };
    let target = code_start + floor;
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    let Ok(page_size) = usize::try_from(page_size) else {
        return Outcome::Failed;
    };
    let page = target & !(page_size - 1);
    let span = target + 4 - page;
    let protect = |protection: c_int| unsafe {
        libc::syscall(libc::SYS_mprotect, page, span, protection as libc::c_long) == 0
    };
    if !protect(libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC) {
        return Outcome::Failed;
    }
    // SAFETY: the page is writable and the 4 bytes are the `mov esi`
    // immediate matched above; Wine has not started a second thread yet.
    unsafe { (target as *mut u32).write_unaligned(0) };
    protect(libc::PROT_READ | libc::PROT_EXEC);
    Outcome::Patched
}
