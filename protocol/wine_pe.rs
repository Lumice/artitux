//! Match Wine PE compatibility fixes for exception and version lookups.
//!
//! Locate the exception-directory cache that Valve Wine's
//! `ntdll: Use cached module exception directory table` (first shipped in
//! GE-Proton11-17) adds to `ntdll.dll`'s `RtlLookupFunctionTable`. The cached
//! lookup returns the exception directory recorded when each module loaded.
//! Builds before it ask `LdrFindEntryForAddress` and read the live directory
//! on every call. Under the cached lookup, Rayman Legends Retold's protected
//! code takes faults that its handlers no longer resolve, and the game
//! crashes a few seconds into play.
//!
//! The cached lookup opens with
//!
//! ```text
//! mov  edx, [exception_dir_table.count]
//! test edx, ~MAX_MODULE_EXCEPTION_DIR_ENTRIES   ; count == 0 or table full
//! je   ldr_fallback
//! ```
//!
//! and [`find_cache_branch`] finds that `je`. `runtime/src/wine_pe.rs`
//! rewrites it to an unconditional `jmp` to the same target in the mapped
//! image, so every lookup takes the pre-cache path.

/// `mov edx, [rip+disp32]`, then (after the displacement) `test edx,
/// 0xfffffdff` and the `je rel32` opcode.
const LOAD_COUNT: [u8; 2] = [0x8b, 0x15];
const TEST_NOT_MAX: [u8; 6] = [0xf7, 0xc2, 0xff, 0xfd, 0xff, 0xff];
const JE_REL32: [u8; 2] = [0x0f, 0x84];
/// The pattern must start within this many bytes of the function entry.
const SEARCH_WINDOW: usize = 64;

const MACHINE_AMD64: u16 = 0x8664;
const PE32_PLUS: u16 = 0x20b;

/// Original and replacement bytes checked again when Wine maps the DLL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Branch {
    pub file_offset: u64,
    pub original: [u8; 6],
    pub replacement: [u8; 6],
}

fn read<const N: usize>(bytes: &[u8], at: u64) -> Option<[u8; N]> {
    let start = usize::try_from(at).ok()?;
    bytes.get(start..start.checked_add(N)?)?.try_into().ok()
}

fn u16_at(bytes: &[u8], at: u64) -> Option<u16> {
    read(bytes, at).map(u16::from_le_bytes)
}

fn u32_at(bytes: &[u8], at: u64) -> Option<u32> {
    read(bytes, at).map(u32::from_le_bytes)
}

struct Image<'a> {
    bytes: &'a [u8],
    sections: u64,
    count: u64,
}

impl Image<'_> {
    /// File offset of a relative virtual address, through the section table.
    fn offset(&self, rva: u32) -> Option<u64> {
        for index in 0..self.count {
            let header = self.sections.checked_add(index.checked_mul(40)?)?;
            let virtual_size = u32_at(self.bytes, header.checked_add(8)?)?;
            let address = u32_at(self.bytes, header.checked_add(12)?)?;
            let raw_size = u32_at(self.bytes, header.checked_add(16)?)?;
            let raw = u32_at(self.bytes, header.checked_add(20)?)?;
            let span = virtual_size.min(raw_size);
            if rva >= address && rva - address < span {
                return u64::from(raw).checked_add(u64::from(rva - address));
            }
        }
        None
    }

    fn name_is(&self, rva: u32, name: &[u8]) -> bool {
        self.offset(rva)
            .and_then(|at| {
                let start = usize::try_from(at).ok()?;
                self.bytes.get(start..start.checked_add(name.len() + 1)?)
            })
            .is_some_and(|found| &found[..name.len()] == name && found[name.len()] == 0)
    }
}

/// File offset of an exported function's code in a PE32+ image.
fn export_offset(image: &Image<'_>, export_directory: u32, name: &[u8]) -> Option<u64> {
    let bytes = image.bytes;
    let directory = image.offset(export_directory)?;
    let functions = u32_at(bytes, directory.checked_add(0x1c)?)?;
    let names = u32_at(bytes, directory.checked_add(0x20)?)?;
    let ordinals = u32_at(bytes, directory.checked_add(0x24)?)?;
    let name_count = u32_at(bytes, directory.checked_add(0x18)?)?;
    let (names, ordinals, functions) = (
        image.offset(names)?,
        image.offset(ordinals)?,
        image.offset(functions)?,
    );
    for index in 0..u64::from(name_count) {
        let name_rva = u32_at(bytes, names.checked_add(index.checked_mul(4)?)?)?;
        if !image.name_is(name_rva, name) {
            continue;
        }
        let ordinal = u16_at(bytes, ordinals.checked_add(index.checked_mul(2)?)?)?;
        let rva = u32_at(bytes, functions.checked_add(u64::from(ordinal) * 4)?)?;
        return image.offset(rva);
    }
    None
}

fn parse(pe: &[u8]) -> Option<(Image<'_>, u32)> {
    if pe.get(..2)? != b"MZ" {
        return None;
    }
    let header = u64::from(u32_at(pe, 0x3c)?);
    if read::<4>(pe, header)? != *b"PE\0\0" || u16_at(pe, header + 4)? != MACHINE_AMD64 {
        return None;
    }
    let count = u64::from(u16_at(pe, header + 6)?);
    let optional_size = u64::from(u16_at(pe, header + 20)?);
    let optional = header + 24;
    if u16_at(pe, optional)? != PE32_PLUS || optional_size < 0x70 + 8 {
        return None;
    }
    let image = Image {
        bytes: pe,
        sections: optional + optional_size,
        count,
    };
    let export_directory = u32_at(pe, optional + 0x70)?;
    Some((image, export_directory))
}

/// The two GE-Proton11-17 version APIs call open_substituted_native_file.
/// When Wine maps a built-in DLL in place of a local file, the helper reads
/// the local version resource. Rayman needs the mapped DLL's version instead.
/// Require both calls and the helper's complete Wine signature comparison.
const BUILTIN_CHECK: &[u8] = &[
    0x48, 0xbe, 0x57, 0x69, 0x6e, 0x65, 0x20, 0x62, 0x75, 0x69, 0x48, 0xbf, 0x6c, 0x74, 0x69, 0x6e,
    0x20, 0x44, 0x4c, 0x4c, 0x48, 0x83, 0xe1, 0xfc, 0x48, 0x8b, 0x41, 0x40, 0x48, 0x8b, 0x59, 0x48,
    0x4c, 0x8d, 0x41, 0x40, 0x48, 0x31, 0xf0, 0x48, 0x31, 0xfb, 0x48, 0x09, 0xd8, 0x74, 0x1c, 0x48,
    0xc7, 0xc3, 0xff, 0xff, 0xff, 0xff,
];

/// Both calls and the helper are in the same .text section in this build.
pub fn find_version_branch(pe: &[u8]) -> Option<Branch> {
    let (image, directory) = parse(pe)?;
    let target = |name: &[u8], delta: u64| {
        let call = export_offset(&image, directory, name)? + delta;
        let [0xe8, a, b, c, d] = read::<5>(pe, call)? else {
            return None;
        };
        (call + 5).checked_add_signed(i64::from(i32::from_le_bytes([a, b, c, d])))
    };
    let helper = target(b"GetFileVersionInfoExW", 0x6c)?;
    if helper != target(b"GetFileVersionInfoSizeExW", 0x99)? {
        return None;
    }
    let check = helper.checked_add(0x15)?;
    if !pe
        .get(usize::try_from(check).ok()?..)?
        .starts_with(BUILTIN_CHECK)
    {
        return None;
    }
    // A zero displacement makes both paths return INVALID_HANDLE_VALUE,
    // leaving the caller to read the version from the mapped module.
    let file_offset = check + 45;
    let original = read::<6>(pe, file_offset)?;
    let mut replacement = original;
    replacement[1] = 0;
    Some(Branch {
        file_offset,
        original,
        replacement,
    })
}

/// Wine may use a Unix path or a Windows path for the executable argument.
pub fn is_rayman(cmdline: &[u8]) -> bool {
    let mut args = cmdline.split(|&b| b == 0).map(|arg| {
        arg.rsplit(|&b| matches!(b, b'/' | b'\\'))
            .next()
            .unwrap_or_default()
    });
    let mut name = args.next().unwrap_or_default();
    if matches!(name, b"wine-preloader" | b"wine64-preloader") {
        name = args.next().unwrap_or_default();
    }
    if matches!(name, b"wine" | b"wine64") {
        name = args.next().unwrap_or_default();
    }
    name.eq_ignore_ascii_case(b"RaymanLegendsRetold.exe")
}

/// Find the cache check's `je` in an x86-64 `ntdll.dll` file image. Requires
/// exactly one match near the start of `RtlLookupFunctionTable`; builds
/// without the cache, and anything ambiguous, return `None`.
pub fn find_cache_branch(pe: &[u8]) -> Option<Branch> {
    let (image, export_directory) = parse(pe)?;
    let function = export_offset(&image, export_directory, b"RtlLookupFunctionTable")?;
    let start = usize::try_from(function).ok()?;
    let code = pe.get(start..)?;
    let pattern_length = LOAD_COUNT.len() + 4 + TEST_NOT_MAX.len() + JE_REL32.len() + 4;
    let mut found = None;
    for at in 0..SEARCH_WINDOW.min(code.len().saturating_sub(pattern_length - 1)) {
        let window = &code[at..at + pattern_length];
        let test = LOAD_COUNT.len() + 4;
        let jump = test + TEST_NOT_MAX.len();
        if window[..2] != LOAD_COUNT
            || window[test..jump] != TEST_NOT_MAX
            || window[jump..jump + 2] != JE_REL32
        {
            continue;
        }
        if found.is_some() {
            return None;
        }
        let original: [u8; 6] = window[jump..jump + 6].try_into().ok()?;
        // NOP + JMP rel32 preserves the displacement and instruction length.
        let mut replacement = original;
        replacement[..2].copy_from_slice(&[0x90, 0xe9]);
        found = Some(Branch {
            replacement,
            file_offset: function + (at + jump) as u64,
            original,
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GE-Proton11-17's `RtlLookupFunctionTable` up to the cache check.
    const GE_11_17: [u8; 59] = [
        0x55, 0x41, 0x55, 0x41, 0x54, 0x57, 0x56, 0x53, // pushes
        0x48, 0x83, 0xec, 0x38, // sub rsp, 0x38
        0x48, 0x8d, 0x6c, 0x24, 0x30, // lea rbp, [rsp+0x30]
        0x4c, 0x8d, 0x2d, 0xa8, 0xb3, 0x04, 0x00, // lea r13, [dynamic_unwind_section]
        0x48, 0x89, 0xcb, // mov rbx, rcx
        0x4c, 0x89, 0xe9, // mov rcx, r13
        0x49, 0x89, 0xd4, // mov r12, rdx
        0x4c, 0x89, 0xc7, // mov rdi, r8
        0xe8, 0x67, 0x5b, 0xff, 0xff, // call RtlEnterCriticalSection
        0x8b, 0x15, 0x91, 0xfc, 0x04, 0x00, // mov edx, [exception_dir_table]
        0xf7, 0xc2, 0xff, 0xfd, 0xff, 0xff, // test edx, 0xfffffdff
        0x0f, 0x84, 0xdd, 0x00, 0x00, 0x00, // je +0xdd
    ];

    /// GE-Proton11-15: the lookup goes straight to `LdrFindEntryForAddress`.
    const GE_11_15: [u8; 33] = [
        0x55, 0x56, 0x53, // pushes
        0x48, 0x83, 0xec, 0x30, // sub rsp, 0x30
        0x48, 0x8d, 0x6c, 0x24, 0x30, // lea rbp, [rsp+0x30]
        0x48, 0x89, 0xd3, // mov rbx, rdx
        0x48, 0x8d, 0x55, 0xf8, // lea rdx, [rbp-8]
        0x4c, 0x89, 0xc6, // mov rsi, r8
        0xe8, 0x45, 0x65, 0xfe, 0xff, // call LdrFindEntryForAddress
        0x89, 0xc2, // mov edx, eax
        0x31, 0xc0, // xor eax, eax
        0x85, 0xd2, // test edx, edx
    ];

    const TEXT_RVA: u32 = 0x1000;
    const TEXT_RAW: u32 = 0x400;
    const FUNCTION_RVA: u32 = 0x1100;
    const EXPORT_RVA: u32 = 0x1800;

    /// A minimal PE32+ image with one `.text` section that holds the code,
    /// and an export directory naming `name` at `FUNCTION_RVA`.
    fn pe(code: &[u8], name: &[u8], machine: u16) -> [u8; 0x1000] {
        let mut image = [0u8; 0x1000];
        image[..2].copy_from_slice(b"MZ");
        let header = 0x80usize;
        image[0x3c..0x40].copy_from_slice(&(header as u32).to_le_bytes());
        image[header..header + 4].copy_from_slice(b"PE\0\0");
        image[header + 4..header + 6].copy_from_slice(&machine.to_le_bytes());
        image[header + 6..header + 8].copy_from_slice(&1u16.to_le_bytes());
        let optional_size = 0xf0u16;
        image[header + 20..header + 22].copy_from_slice(&optional_size.to_le_bytes());
        let optional = header + 24;
        image[optional..optional + 2].copy_from_slice(&PE32_PLUS.to_le_bytes());
        image[optional + 0x70..optional + 0x74].copy_from_slice(&EXPORT_RVA.to_le_bytes());
        let section = optional + optional_size as usize;
        image[section..section + 5].copy_from_slice(b".text");
        image[section + 8..section + 12].copy_from_slice(&0x1000u32.to_le_bytes());
        image[section + 12..section + 16].copy_from_slice(&TEXT_RVA.to_le_bytes());
        image[section + 16..section + 20].copy_from_slice(&0xc00u32.to_le_bytes());
        image[section + 20..section + 24].copy_from_slice(&TEXT_RAW.to_le_bytes());
        let file = |rva: u32| (rva - TEXT_RVA + TEXT_RAW) as usize;
        let at = file(FUNCTION_RVA);
        image[at..at + code.len()].copy_from_slice(code);
        let directory = file(EXPORT_RVA);
        let (functions, names, ordinals, strings) = (
            EXPORT_RVA + 0x40,
            EXPORT_RVA + 0x48,
            EXPORT_RVA + 0x50,
            EXPORT_RVA + 0x60,
        );
        image[directory + 0x18..directory + 0x1c].copy_from_slice(&2u32.to_le_bytes());
        image[directory + 0x1c..directory + 0x20].copy_from_slice(&functions.to_le_bytes());
        image[directory + 0x20..directory + 0x24].copy_from_slice(&names.to_le_bytes());
        image[directory + 0x24..directory + 0x28].copy_from_slice(&ordinals.to_le_bytes());
        // Export 0 is a decoy whose name only starts with `name`.
        let decoy = strings;
        let real = strings + 0x40;
        let put = |image: &mut [u8; 0x1000], rva: u32, value: &[u8]| {
            let at = file(rva);
            image[at..at + value.len()].copy_from_slice(value);
        };
        put(&mut image, functions, &0x1000u32.to_le_bytes());
        put(&mut image, functions + 4, &FUNCTION_RVA.to_le_bytes());
        put(&mut image, names, &decoy.to_le_bytes());
        put(&mut image, names + 4, &real.to_le_bytes());
        put(&mut image, ordinals, &0u16.to_le_bytes());
        put(&mut image, ordinals + 2, &1u16.to_le_bytes());
        put(&mut image, decoy, name);
        put(&mut image, decoy + name.len() as u32, b"Ex\0");
        put(&mut image, real, name);
        image
    }

    #[test]
    fn finds_ge_proton_11_17_cache_check() {
        let image = pe(&GE_11_17, b"RtlLookupFunctionTable", MACHINE_AMD64);
        let branch = find_cache_branch(&image).unwrap();
        let expected = (FUNCTION_RVA - TEXT_RVA + TEXT_RAW) as u64 + 53;
        assert_eq!(branch.file_offset, expected);
        assert_eq!(branch.original, [0x0f, 0x84, 0xdd, 0x00, 0x00, 0x00]);
        assert_eq!(branch.replacement, [0x90, 0xe9, 0xdd, 0x00, 0x00, 0x00]);
    }

    #[test]
    fn ignores_builds_without_the_cache() {
        let image = pe(&GE_11_15, b"RtlLookupFunctionTable", MACHINE_AMD64);
        assert_eq!(find_cache_branch(&image), None);
    }

    #[test]
    fn ignores_an_already_rewritten_branch() {
        let mut code = GE_11_17;
        code[53] = 0x90;
        code[54] = 0xe9;
        let image = pe(&code, b"RtlLookupFunctionTable", MACHINE_AMD64);
        assert_eq!(find_cache_branch(&image), None);
    }

    #[test]
    fn rejects_ambiguous_matches() {
        let mut code = [0x90u8; 64];
        code[..18].copy_from_slice(&GE_11_17[41..]);
        code[20..38].copy_from_slice(&GE_11_17[41..]);
        let image = pe(&code, b"RtlLookupFunctionTable", MACHINE_AMD64);
        assert_eq!(find_cache_branch(&image), None);
    }

    #[test]
    fn needs_the_export_and_an_amd64_image() {
        let image = pe(&GE_11_17, b"RtlLookupFunctionEntry", MACHINE_AMD64);
        assert_eq!(find_cache_branch(&image), None);
        let image = pe(&GE_11_17, b"RtlLookupFunctionTable", 0x14c);
        assert_eq!(find_cache_branch(&image), None);
        let image = pe(&GE_11_17, b"RtlLookupFunctionTable", MACHINE_AMD64);
        assert_eq!(find_cache_branch(&image[..0x200]), None);
        assert_eq!(find_cache_branch(&[0u8; 64]), None);
    }

    fn version_image() -> [u8; 0x1000] {
        let mut image = pe(&[], b"GetFileVersionInfoSizeExW", MACHINE_AMD64);
        // Replace the decoy with the second API. The fixture has distinct
        // section RVAs and file offsets, unlike the installed GE image.
        image[0xc60..0xc75].copy_from_slice(b"GetFileVersionInfoExW");
        image[0xc75] = 0;
        for call in [0x46c, 0x599] {
            image[call] = 0xe8;
            image[call + 1..call + 5].copy_from_slice(&(0x700i32 - call as i32 - 5).to_le_bytes());
        }
        image[0x715..0x715 + BUILTIN_CHECK.len()].copy_from_slice(BUILTIN_CHECK);
        image
    }

    #[test]
    fn version_lookup_falls_back_to_the_mapped_module() {
        let image = version_image();
        let branch = find_version_branch(&image).unwrap();
        assert_eq!(branch.file_offset, 0x742);
        assert_eq!(branch.original, [0x74, 0x1c, 0x48, 0xc7, 0xc3, 0xff]);
        assert_eq!(branch.replacement, [0x74, 0, 0x48, 0xc7, 0xc3, 0xff]);
    }

    #[test]
    fn version_lookup_requires_both_calls_and_the_exact_helper() {
        for index in [0x46c, 0x59a, 0x715, 0x743, 0x74a, 0xc60, 0xca0] {
            let mut image = version_image();
            image[index] ^= 1;
            assert_eq!(find_version_branch(&image), None);
        }
    }

    #[test]
    fn only_match_the_game_basename() {
        assert!(is_rayman(b"wine64\0C:\\games\\RaymanLegendsRetold.exe\0"));
        assert!(is_rayman(b"/games/raymanlegendsretold.EXE"));
        assert!(!is_rayman(b"wine\0other.exe\0RaymanLegendsRetold.exe\0"));
        assert!(!is_rayman(b"wine\0RaymanLegendsRetold.exe.bak\0"));
    }
}
