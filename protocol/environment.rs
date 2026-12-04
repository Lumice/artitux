//! The `WINEDLLOVERRIDES` string manipulation Artitux needs to force native
//! DLL overrides for a detected game process: which DLLs to override, and
//! how to parse/extend the existing `;`-delimited value without duplicating
//! an entry. Pure byte-slice logic so it can be unit tested without libc;
//! `runtime/src/environment.rs` owns reading/writing the actual environment
//! variable and deciding whether the current process is a game process.
use core::ffi::CStr;

pub const OVERRIDES: [&CStr; 13] = [
    c"winmm",
    c"version",
    c"artifact",
    c"d3d9",
    c"d3d10",
    c"d3d11",
    c"d3d12",
    c"dinput8",
    c"dsound",
    c"dxgi",
    c"hid",
    c"wininet",
    c"winhttp",
];

pub fn already_present(existing: &[u8], dll: &[u8]) -> bool {
    dll.is_empty()
        || existing.split(|&byte| byte == b';').any(|entry| {
            let names = entry.split(|&byte| byte == b'=').next().unwrap_or_default();
            names.split(|&byte| byte == b',').any(|name| {
                name.trim_ascii()
                    .split_at_checked(dll.len())
                    .is_some_and(|(stem, suffix)| {
                        stem.eq_ignore_ascii_case(dll)
                            && (suffix.is_empty() || suffix.eq_ignore_ascii_case(b".dll"))
                    })
            })
        })
}

pub fn override_capacity(existing: Option<usize>, dll_length: usize) -> Option<usize> {
    let prefix = match existing {
        Some(length) => length.checked_add(1)?,
        None => 0,
    };
    prefix.checked_add(dll_length)?.checked_add(5)
}

/// Artifact presents exactly this many processors (KUSER and CPUID), while
/// Wine checks some requests against its own processor count. When the two
/// disagree, requests sized for 16 CPUs fail:
/// - On larger hosts, Wine's `SystemFunction036` rejects random bytes sized
///   for 16 CPUs, so `rand_s` and `std::random_device` fail (Planet Zoo 2's
///   DirectStorage stops at startup).
/// - On smaller hosts, VMProtect sets a 16-CPU process affinity mask, Wine
///   returns `STATUS_INVALID_PARAMETER`, and the game shows "Initialization
///   error 5" (Rayman Legends Retold).
pub const ARTIFACT_MAX_CPUS: usize = 16;

/// `"16:"`, up to 16 four-digit CPU numbers with separators, and a NUL.
pub const CPU_TOPOLOGY_CAPACITY: usize = 3 + ARTIFACT_MAX_CPUS * 5 + 1;

/// Builds a NUL-terminated `WINE_CPU_TOPOLOGY` value that gives Wine exactly
/// `ARTIFACT_MAX_CPUS` logical processors from `cpus` (ascending host CPU
/// numbers): the first 16 on larger hosts, and the host CPUs repeated in
/// order on smaller ones. Returns the value length without the NUL, or `None`
/// when the host already has exactly 16, `cpus` is empty, or a CPU number
/// does not fit.
pub fn cpu_topology(
    cpus: impl IntoIterator<Item = usize>,
    output: &mut [u8; CPU_TOPOLOGY_CAPACITY],
) -> Option<usize> {
    let mut chosen = [0usize; ARTIFACT_MAX_CPUS];
    let mut found = 0;
    let mut more = false;
    for cpu in cpus {
        if found == ARTIFACT_MAX_CPUS {
            more = true;
            break;
        }
        chosen[found] = cpu;
        found += 1;
    }
    if found == 0 || (found == ARTIFACT_MAX_CPUS && !more) {
        return None;
    }
    for index in found..ARTIFACT_MAX_CPUS {
        chosen[index] = chosen[index % found];
    }
    write_topology(&chosen, output)
}

fn write_topology(cpus: &[usize], output: &mut [u8; CPU_TOPOLOGY_CAPACITY]) -> Option<usize> {
    let mut position = 0;
    let mut push = |byte: u8| {
        *output.get_mut(position)? = byte;
        position += 1;
        Some(())
    };
    push_decimal(&mut push, cpus.len())?;
    push(b':')?;
    for (index, &cpu) in cpus.iter().enumerate() {
        if cpu > 9999 {
            return None;
        }
        if index > 0 {
            push(b',')?;
        }
        push_decimal(&mut push, cpu)?;
    }
    push(0)?;
    Some(position - 1)
}

fn push_decimal(push: &mut impl FnMut(u8) -> Option<()>, value: usize) -> Option<()> {
    let mut digits = [0u8; 20];
    let mut length = 0;
    let mut rest = value;
    loop {
        digits[length] = b'0' + (rest % 10) as u8;
        length += 1;
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    digits[..length]
        .iter()
        .rev()
        .try_for_each(|&digit| push(digit))
}

#[cfg(test)]
mod tests {
    use super::{CPU_TOPOLOGY_CAPACITY, OVERRIDES, already_present, cpu_topology};

    #[test]
    fn recognizes_existing_dll_overrides() {
        for (existing, expected) in [
            ("dxgi=b", true),
            ("d3d11,DXGI=b", true),
            ("hid=n; D3D11.dll, DxGi.DLL =b", true),
            ("dxgi=", true),
            ("dxgi2,dxgihelper.dll=b", false),
            ("hid=dxgi", false),
            ("", false),
        ] {
            assert_eq!(
                already_present(existing.as_bytes(), b"dxgi"),
                expected,
                "{existing}"
            );
        }
    }

    struct Topology([u8; CPU_TOPOLOGY_CAPACITY], usize);

    impl Topology {
        fn bytes(&self) -> &[u8] {
            &self.0[..self.1]
        }
    }

    fn topology(cpus: impl IntoIterator<Item = usize>) -> Option<Topology> {
        let mut output = [0xff; CPU_TOPOLOGY_CAPACITY];
        let length = cpu_topology(cpus, &mut output)?;
        assert_eq!(output[length], 0);
        Some(Topology(output, length))
    }

    #[test]
    fn artifact_is_forced_native_for_game_processes() {
        assert!(OVERRIDES.iter().any(|dll| dll.to_bytes() == b"artifact"));
    }

    #[test]
    fn hosts_with_exactly_sixteen_cpus_are_left_alone() {
        assert!(topology(0..16).is_none());
        assert!(topology([]).is_none());
    }

    #[test]
    fn smaller_hosts_repeat_their_cpus_up_to_sixteen() {
        assert_eq!(
            topology(0..12).as_ref().map(Topology::bytes),
            Some(b"16:0,1,2,3,4,5,6,7,8,9,10,11,0,1,2,3".as_slice())
        );
        assert_eq!(
            topology(0..8).as_ref().map(Topology::bytes),
            Some(b"16:0,1,2,3,4,5,6,7,0,1,2,3,4,5,6,7".as_slice())
        );
        assert_eq!(
            topology([5]).as_ref().map(Topology::bytes),
            Some(b"16:5,5,5,5,5,5,5,5,5,5,5,5,5,5,5,5".as_slice())
        );
        assert_eq!(
            topology([2, 7, 9]).as_ref().map(Topology::bytes),
            Some(b"16:2,7,9,2,7,9,2,7,9,2,7,9,2,7,9,2".as_slice())
        );
    }

    #[test]
    fn larger_hosts_are_capped_to_the_first_sixteen_cpus() {
        assert_eq!(
            topology(0..32).as_ref().map(Topology::bytes),
            Some(b"16:0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15".as_slice())
        );
        assert_eq!(
            topology(0..17).as_ref().map(Topology::bytes),
            Some(b"16:0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15".as_slice())
        );
    }

    #[test]
    fn sparse_affinity_masks_keep_their_cpu_numbers() {
        assert_eq!(
            topology((0..40).map(|cpu| cpu * 2 + 1))
                .as_ref()
                .map(Topology::bytes),
            Some(b"16:1,3,5,7,9,11,13,15,17,19,21,23,25,27,29,31".as_slice())
        );
    }

    #[test]
    fn four_digit_cpu_numbers_fit_and_larger_ones_are_rejected() {
        let value = topology(9980..10000).expect("four-digit CPUs fit");
        assert_eq!(value.bytes().len(), 3 + 16 * 4 + 15);
        assert!(topology(9990..10010).is_none());
    }
}
