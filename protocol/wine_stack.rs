//! Locate the thread-stack floor that Valve Wine's
//! `ntdll: HACK: Allocate 64 bit thread stack at a bit higher addresses`
//! (CW-Bug-Id 21305, first shipped in GE-Proton11-17) adds to `ntdll.so`'s
//! `init_thread_stack`: `virtual_alloc_thread_stack(&stack, 0x500000, ...)`.
//! The raised floor moves the main thread's stack from `0x100000` to
//! `0x500000`, and Rayman Legends Retold's protected code then derives an
//! invalid pointer and crashes. Wine builds without the hack pass zero.
//!
//! `runtime/src/wine_stack.rs` maps the loaded `ntdll.so`, asks
//! [`find_floor`] for the immediate, and zeroes it.

/// The floor the hack passes as `virtual_alloc_thread_stack`'s `limit_low`.
pub const HACK_FLOOR: u32 = 0x0050_0000;

/// `mov esi, HACK_FLOOR`: the second System V argument.
const MOV_ESI_FLOOR: [u8; 5] = [0xbe, 0x00, 0x00, 0x50, 0x00];
/// The call must follow within this many bytes of the `mov`.
const CALL_WINDOW: usize = 40;

const SHT_SYMTAB: u32 = 2;
const STT_FUNC: u8 = 2;

/// Address and size of a function symbol, relative to the image base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Function {
    pub address: u64,
    pub size: u64,
}

/// The two `ntdll.so` functions the patch site is identified by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Symbols {
    pub init_thread_stack: Function,
    pub virtual_alloc_thread_stack: Function,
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

fn u64_at(bytes: &[u8], at: u64) -> Option<u64> {
    read(bytes, at).map(u64::from_le_bytes)
}

fn name_at(bytes: &[u8], strings: (u64, u64), offset: u32) -> Option<&[u8]> {
    let (start, size) = strings;
    if u64::from(offset) >= size {
        return None;
    }
    let from = usize::try_from(start.checked_add(u64::from(offset))?).ok()?;
    let end = usize::try_from(start.checked_add(size)?).ok()?;
    let table = bytes.get(from..end)?;
    let length = table.iter().position(|&byte| byte == 0)?;
    Some(&table[..length])
}

/// Find `init_thread_stack` and `virtual_alloc_thread_stack` in the static
/// symbol table of an ELF64 little-endian `ntdll.so` file image. Stripped
/// builds have no `.symtab` and return `None`.
pub fn find_symbols(elf: &[u8]) -> Option<Symbols> {
    if elf.get(..6)? != b"\x7fELF\x02\x01" {
        return None;
    }
    let section_offset = u64_at(elf, 0x28)?;
    let entry_size = u64::from(u16_at(elf, 0x3a)?);
    let count = u64::from(u16_at(elf, 0x3c)?);
    if entry_size < 64 {
        return None;
    }
    let section = |index: u64| section_offset.checked_add(index.checked_mul(entry_size)?);
    let mut init = None;
    let mut alloc = None;
    for index in 0..count {
        let header = section(index)?;
        if u32_at(elf, header.checked_add(4)?)? != SHT_SYMTAB {
            continue;
        }
        let symbols = u64_at(elf, header.checked_add(0x18)?)?;
        let symbols_size = u64_at(elf, header.checked_add(0x20)?)?;
        let link = u64::from(u32_at(elf, header.checked_add(0x28)?)?);
        let symbol_size = u64_at(elf, header.checked_add(0x38)?)?;
        if symbol_size < 24 || link >= count {
            return None;
        }
        let strings_header = section(link)?;
        let strings = (
            u64_at(elf, strings_header.checked_add(0x18)?)?,
            u64_at(elf, strings_header.checked_add(0x20)?)?,
        );
        for entry in 0..symbols_size / symbol_size {
            let symbol = symbols.checked_add(entry.checked_mul(symbol_size)?)?;
            if read::<1>(elf, symbol.checked_add(4)?)?[0] & 0xf != STT_FUNC {
                continue;
            }
            let function = Function {
                address: u64_at(elf, symbol.checked_add(8)?)?,
                size: u64_at(elf, symbol.checked_add(16)?)?,
            };
            match name_at(elf, strings, u32_at(elf, symbol)?) {
                Some(b"init_thread_stack") => init = Some(function),
                Some(b"virtual_alloc_thread_stack") => alloc = Some(function),
                _ => {}
            }
        }
    }
    Some(Symbols {
        init_thread_stack: init?,
        virtual_alloc_thread_stack: alloc?,
    })
}

/// Offset in `code` of the 4-byte floor immediate, given the bytes of
/// `init_thread_stack` loaded at `code_address` and the address of
/// `virtual_alloc_thread_stack`. Requires exactly one `mov esi, 0x500000`
/// followed by a direct call to that function; anything else (no hack, a
/// different compiler shape, an ambiguous match) returns `None`.
pub fn find_floor(code: &[u8], code_address: u64, callee: u64) -> Option<usize> {
    let mut found = None;
    for start in 0..code.len().saturating_sub(MOV_ESI_FLOOR.len() - 1) {
        if code[start..].starts_with(&MOV_ESI_FLOOR) && calls(code, start + 5, code_address, callee)
        {
            if found.is_some() {
                return None;
            }
            found = Some(start + 1);
        }
    }
    found
}

fn calls(code: &[u8], from: usize, code_address: u64, callee: u64) -> bool {
    let end = code.len().min(from + CALL_WINDOW);
    (from..end).any(|at| {
        code[at] == 0xe8
            && code
                .get(at + 1..at + 5)
                .and_then(|bytes| bytes.try_into().ok())
                .map(i32::from_le_bytes)
                .is_some_and(|displacement| {
                    let next = code_address.wrapping_add(at as u64 + 5);
                    next.wrapping_add_signed(i64::from(displacement)) == callee
                })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GE-Proton11-17's `init_thread_stack` around the native stack call.
    const GE_11_17: [u8; 21] = [
        0x41, 0xb9, 0x01, 0x00, 0x00, 0x00, // mov r9d, 1
        0xbe, 0x00, 0x00, 0x50, 0x00, // mov esi, 0x500000
        0x4c, 0x89, 0xf7, // mov rdi, r14
        0x48, 0x89, 0x83, 0xa8, 0x03, 0x00, 0x00, // mov [rbx+0x3a8], rax
    ];

    fn with_call(prefix: &[u8], at: u64, callee: u64) -> ([u8; 64], usize) {
        let mut code = [0x90u8; 64];
        code[..prefix.len()].copy_from_slice(prefix);
        let call = prefix.len();
        let next = at + call as u64 + 5;
        code[call] = 0xe8;
        code[call + 1..call + 5]
            .copy_from_slice(&((callee as i64 - next as i64) as i32).to_le_bytes());
        (code, call + 5)
    }

    #[test]
    fn finds_ge_proton_11_17_floor() {
        // 0x6e240 in the shipped ntdll.so; the call lands at 0x7bf20.
        let (code, _) = with_call(&GE_11_17, 0x6e240, 0x7bf20);
        assert_eq!(find_floor(&code, 0x6e240, 0x7bf20), Some(7));
    }

    #[test]
    fn ignores_floor_without_matching_call() {
        let (code, _) = with_call(&GE_11_17, 0x6e240, 0x7bf20);
        assert_eq!(find_floor(&code, 0x6e240, 0x7bf24), None);
        assert_eq!(find_floor(&GE_11_17, 0x6e240, 0x7bf20), None);
    }

    #[test]
    fn ignores_builds_without_the_hack() {
        // Proton Experimental: xor esi, esi; call virtual_alloc_thread_stack.
        let (code, _) = with_call(&[0x31, 0xf6], 0x6bc8f, 0x793e0);
        assert_eq!(find_floor(&code, 0x6bc8f, 0x793e0), None);
    }

    #[test]
    fn rejects_ambiguous_matches() {
        let mut twice = [0x90u8; 128];
        let (first, used) = with_call(&GE_11_17, 0x1000, 0x2000);
        twice[..used].copy_from_slice(&first[..used]);
        let (second, used2) = with_call(&GE_11_17, 0x1000 + used as u64, 0x2000);
        twice[used..used + used2].copy_from_slice(&second[..used2]);
        assert_eq!(find_floor(&twice, 0x1000, 0x2000), None);
    }

    #[test]
    fn rejects_calls_beyond_the_window() {
        let mut prefix = [0x90u8; 5 + CALL_WINDOW];
        prefix[..5].copy_from_slice(&MOV_ESI_FLOOR);
        let (code, _) = with_call(&prefix, 0x1000, 0x2000);
        assert_eq!(find_floor(&code, 0x1000, 0x2000), None);
    }

    /// A minimal ELF64 image: null section, `.symtab`, `.strtab`.
    fn elf(names: &[(&[u8], u8, u64, u64)]) -> [u8; 1024] {
        let mut image = [0u8; 1024];
        image[..6].copy_from_slice(b"\x7fELF\x02\x01");
        let sections = 0x40u64;
        image[0x28..0x30].copy_from_slice(&sections.to_le_bytes());
        image[0x3a..0x3c].copy_from_slice(&64u16.to_le_bytes());
        image[0x3c..0x3e].copy_from_slice(&3u16.to_le_bytes());
        let symbols = 0x100u64;
        let strings = 0x300u64;
        let mut string_size = 1u64;
        for (index, &(name, kind, address, size)) in names.iter().enumerate() {
            let entry = (symbols + 24 * (index as u64 + 1)) as usize;
            image[entry..entry + 4].copy_from_slice(&(string_size as u32).to_le_bytes());
            image[entry + 4] = kind;
            image[entry + 8..entry + 16].copy_from_slice(&address.to_le_bytes());
            image[entry + 16..entry + 24].copy_from_slice(&size.to_le_bytes());
            let at = (strings + string_size) as usize;
            image[at..at + name.len()].copy_from_slice(name);
            string_size += name.len() as u64 + 1;
        }
        let symtab = (sections + 64) as usize;
        image[symtab + 4..symtab + 8].copy_from_slice(&SHT_SYMTAB.to_le_bytes());
        image[symtab + 0x18..symtab + 0x20].copy_from_slice(&symbols.to_le_bytes());
        let table_size = 24 * (names.len() as u64 + 1);
        image[symtab + 0x20..symtab + 0x28].copy_from_slice(&table_size.to_le_bytes());
        image[symtab + 0x28..symtab + 0x2c].copy_from_slice(&2u32.to_le_bytes());
        image[symtab + 0x38..symtab + 0x40].copy_from_slice(&24u64.to_le_bytes());
        let strtab = (sections + 128) as usize;
        image[strtab + 4..strtab + 8].copy_from_slice(&3u32.to_le_bytes());
        image[strtab + 0x18..strtab + 0x20].copy_from_slice(&strings.to_le_bytes());
        image[strtab + 0x20..strtab + 0x28].copy_from_slice(&string_size.to_le_bytes());
        image
    }

    #[test]
    fn reads_function_symbols() {
        let image = elf(&[
            (b"init_thread_stack_extra", STT_FUNC, 1, 1),
            (b"init_thread_stack", STT_FUNC, 0x6e010, 0x2b0),
            (
                b"virtual_alloc_thread_stack",
                0x10 | STT_FUNC,
                0x7bf20,
                0x200,
            ),
        ]);
        assert_eq!(
            find_symbols(&image),
            Some(Symbols {
                init_thread_stack: Function {
                    address: 0x6e010,
                    size: 0x2b0
                },
                virtual_alloc_thread_stack: Function {
                    address: 0x7bf20,
                    size: 0x200
                },
            })
        );
    }

    #[test]
    fn needs_both_function_symbols() {
        let object = 1;
        let image = elf(&[
            (b"init_thread_stack", STT_FUNC, 0x6e010, 0x2b0),
            (b"virtual_alloc_thread_stack", object, 0x7bf20, 0x200),
        ]);
        assert_eq!(find_symbols(&image), None);
        assert_eq!(find_symbols(&[0u8; 64]), None);
        assert_eq!(find_symbols(&image[..0x50]), None);
    }
}
