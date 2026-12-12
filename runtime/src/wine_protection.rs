//! Shared protection handling for Wine's private code mappings.
use core::ffi::c_int;

#[derive(Debug, PartialEq)]
struct RestoreFailed;

fn with_write_access(
    original: c_int,
    mut protect: impl FnMut(c_int) -> bool,
    edit: impl FnOnce() -> bool,
) -> Result<bool, RestoreFailed> {
    let writable = original | libc::PROT_READ | libc::PROT_WRITE;
    if original == writable {
        return Ok(edit());
    }
    if !protect(writable) {
        return Ok(false);
    }
    let changed = edit();
    if !protect(original) {
        return Err(RestoreFailed);
    }
    Ok(changed)
}

/// SAFETY: the caller owns the private mapping covering the edit, knows its
/// original protection, and must finish the edit before returning.
#[cfg(not(test))]
pub(crate) unsafe fn edit_code(
    target: usize,
    length: usize,
    original: c_int,
    edit: impl FnOnce() -> bool,
) -> bool {
    let Ok(size) = usize::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }) else {
        return false;
    };
    if !size.is_power_of_two() {
        return false;
    }
    let page = target & !(size - 1);
    let span = target - page + length;
    let protect = |prot: c_int| unsafe {
        libc::syscall(libc::SYS_mprotect, page, span, prot as libc::c_long) == 0
    };
    with_write_access(original, protect, edit).unwrap_or_else(|_| {
        // Never resume the application with unexpectedly writable code.
        crate::artifact_loader::fatal(b"artitux: failed to restore Wine page permissions\n")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const RX: c_int = libc::PROT_READ | libc::PROT_EXEC;

    #[test]
    fn restoration_is_required_even_when_the_bytes_did_not_match() {
        for changed in [false, true] {
            let mut calls = Vec::new();
            let result = with_write_access(
                RX,
                |prot| {
                    calls.push(prot);
                    prot != RX
                },
                || changed,
            );
            assert_eq!(calls, [RX | libc::PROT_WRITE, RX]);
            assert_eq!(result, Err(RestoreFailed));
            assert_eq!(with_write_access(RX, |_| true, || changed), Ok(changed));
        }
    }

    #[test]
    fn denied_write_skips_edit_and_existing_access_skips_mprotect() {
        assert_eq!(with_write_access(RX, |_| false, || panic!()), Ok(false));
        assert_eq!(
            with_write_access(RX | libc::PROT_WRITE, |_| panic!(), || true),
            Ok(true)
        );
    }
}
