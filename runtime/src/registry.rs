//! Writes a `HwProfileGuid` registry key into `$WINEPREFIX/system.reg` on
//! first run, by appending a section directly to the file (locked, and
//! checked to actually be a Wine registry file first) rather than going
//! through Wine to do it. Some Reflex clients query this key as part of
//! their hardware-identity checks; without it present, the query behaves
//! differently than on a real Windows installation that has one.
#[cfg(feature = "debug")]
use core::ffi::c_char;
use core::ffi::{CStr, c_void};

const REGISTRY_NAME: &CStr = c"/system.reg";
const DONE_ENV: &CStr = c"ARTITUX_HWPROFILE";
const WINE_REGISTRY_MAGIC: &[u8] = b"WINE REGISTRY";
const PROFILE_HEADER: &CStr =
    c"[System\\\\CurrentControlSet\\\\Control\\\\IDConfigDB\\\\Hardware Profiles\\\\0001]";
const GUID_ASSIGNMENT: &[u8] = b"\"HwProfileGuid\"=";
const GUID_VALUE: &CStr = c"\"HwProfileGuid\"=\"{12345678-1234-1234-1234-123456789012}\"";

#[cfg(feature = "debug")]
unsafe extern "C" {
    fn debug_log(message: *const c_char);
}

fn log(message: &CStr) {
    #[cfg(feature = "debug")]
    unsafe {
        debug_log(message.as_ptr());
    }
    #[cfg(not(feature = "debug"))]
    let _ = message;
}

fn registry_file_is_valid(file: *mut libc::FILE) -> bool {
    let mut header = [0u8; 64];
    unsafe { libc::rewind(file) };
    let read = unsafe { libc::fread(header.as_mut_ptr().cast::<c_void>(), 1, header.len(), file) };
    read >= WINE_REGISTRY_MAGIC.len() && header.starts_with(WINE_REGISTRY_MAGIC)
}

fn registry_already_present(file: *mut libc::FILE) -> Result<bool, ()> {
    let mut buffer = [0; 4096];
    let mut line_start = true;
    let mut in_profile = false;
    unsafe { libc::rewind(file) };
    while !unsafe { libc::fgets(buffer.as_mut_ptr(), buffer.len() as _, file) }.is_null() {
        let bytes = unsafe { CStr::from_ptr(buffer.as_ptr()) }.to_bytes();
        if line_start {
            if bytes.starts_with(b"[") {
                in_profile = bytes
                    .get(..PROFILE_HEADER.to_bytes().len())
                    .is_some_and(|key| key.eq_ignore_ascii_case(PROFILE_HEADER.to_bytes()));
            } else if in_profile
                && bytes
                    .get(..GUID_ASSIGNMENT.len())
                    .is_some_and(|value| value.eq_ignore_ascii_case(GUID_ASSIGNMENT))
            {
                return Ok(true);
            }
        }
        // A long registry value may span several reads.
        line_start = bytes.ends_with(b"\n");
    }
    if unsafe { libc::ferror(file) } != 0 {
        Err(())
    } else {
        Ok(false)
    }
}

fn mark_done() {
    unsafe { libc::setenv(DONE_ENV.as_ptr(), c"1".as_ptr(), 1) };
}

pub(crate) fn init_registry() {
    let done = unsafe { libc::getenv(DONE_ENV.as_ptr()) };
    if !done.is_null() {
        return;
    }
    let prefix = unsafe { libc::getenv(c"WINEPREFIX".as_ptr()) };
    if prefix.is_null() {
        return;
    }
    let prefix = unsafe { CStr::from_ptr(prefix) }.to_bytes();
    let mut path = [0u8; libc::PATH_MAX as usize];
    if prefix.len() + REGISTRY_NAME.to_bytes_with_nul().len() > path.len() {
        return;
    }
    path[..prefix.len()].copy_from_slice(prefix);
    path[prefix.len()..prefix.len() + REGISTRY_NAME.to_bytes_with_nul().len()]
        .copy_from_slice(REGISTRY_NAME.to_bytes_with_nul());
    if unsafe { libc::access(path.as_ptr().cast(), libc::F_OK) } != 0 {
        return;
    }
    let file = unsafe { libc::fopen(path.as_ptr().cast(), c"r+".as_ptr()) };
    if file.is_null() {
        log(c"hwprofile_guid: could not open system.reg");
        return;
    }
    if unsafe { libc::flock(libc::fileno(file), libc::LOCK_EX) } != 0 {
        unsafe { libc::fclose(file) };
        return;
    }
    if !registry_file_is_valid(file) {
        log(c"hwprofile_guid: system.reg is not a Wine registry file; skipping");
        unsafe {
            libc::flock(libc::fileno(file), libc::LOCK_UN);
            libc::fclose(file);
        }
        return;
    }
    match registry_already_present(file) {
        Ok(false) => {}
        Ok(true) => {
            unsafe { libc::fclose(file) };
            mark_done();
            return;
        }
        Err(()) => {
            unsafe { libc::fclose(file) };
            log(c"hwprofile_guid: failed to read system.reg");
            return;
        }
    }
    if unsafe { libc::fseek(file, 0, libc::SEEK_END) } != 0 {
        unsafe {
            libc::flock(libc::fileno(file), libc::LOCK_UN);
            libc::fclose(file);
        }
        return;
    }
    let written = unsafe {
        libc::fprintf(
            file,
            c"\n%s\n%s\n".as_ptr(),
            PROFILE_HEADER.as_ptr(),
            GUID_VALUE.as_ptr(),
        )
    };
    // fclose flushes the stream while the descriptor still holds LOCK_EX.
    let closed = unsafe { libc::fclose(file) };
    if written >= 0 && closed == 0 {
        mark_done();
        log(c"hwprofile_guid: wrote HwProfileGuid into system.reg");
    } else {
        log(c"hwprofile_guid: failed to write HwProfileGuid into system.reg");
    }
}
