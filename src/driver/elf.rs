//! Inspect the linked artifact before publishing it. No execution or disassembly.
use std::{fs, path::Path};

pub(super) fn check(path: &Path) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    inspect(&bytes).map_err(|e| format!("--check-binary: {e}"))
}
fn inspect(b: &[u8]) -> Result<(), &'static str> {
    if b.len() < 64 || &b[..7] != b"\x7fELF\x02\x01\x01" {
        return Err("expected little-endian ELF64");
    }
    let u16at = |i: usize| u16::from_le_bytes(b[i..i + 2].try_into().unwrap());
    let u32at = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let u64at = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
    let machine = match std::env::consts::ARCH {
        "x86_64" => 62,
        "aarch64" => 183,
        _ => return Err("unsupported ELF target"),
    };
    if !matches!(u16at(16), 2 | 3)
        || u16at(18) != machine
        || u32at(20) != 1
        || u16at(52) != 64
        || u16at(54) != 56
    {
        return Err("invalid executable header");
    }
    let count = u16at(56) as u64;
    let start = u64at(32);
    if start < 64
        || start
            .checked_add(count * 56)
            .is_none_or(|end| end > b.len() as u64)
    {
        return Err("invalid program header table");
    }
    let mut entry = false;
    let mut stack = false;
    let mut regions = Vec::new();
    for n in 0..count {
        let i = (start + n * 56) as usize;
        let kind = u32at(i);
        let flags = u32at(i + 4);
        let (off, addr, size, mem, align) = (
            u64at(i + 8),
            u64at(i + 16),
            u64at(i + 32),
            u64at(i + 40),
            u64at(i + 48),
        );
        if kind == 0 {
            continue;
        }
        if off.checked_add(size).is_none_or(|end| end > b.len() as u64) {
            return Err("segment exceeds file bounds");
        }
        if kind == 0x6474e551 {
            if stack || flags & 1 != 0 {
                return Err("duplicate or executable GNU stack");
            }
            stack = true;
        }
        if kind != 1 {
            continue;
        }
        if size > mem
            || addr.checked_add(mem).is_none()
            || align > 1 && (!align.is_power_of_two() || off % align != addr % align)
        {
            return Err("invalid load segment");
        }
        if flags & 3 == 3 {
            return Err("writable executable segment");
        }
        if flags & 1 != 0 && (addr..addr + size).contains(&u64at(24)) {
            entry = true;
        }
        if mem != 0 {
            regions.push((addr, addr + mem));
        }
    }
    regions.sort_unstable();
    if regions.windows(2).any(|p| p[0].1 > p[1].0) {
        return Err("overlapping load segments");
    }
    if !entry {
        return Err("entry outside executable file-backed segments");
    }
    if !stack {
        return Err("missing GNU stack policy");
    }
    Ok(())
}

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
#[test]
fn rejects_corrupt_load_permissions_and_header_offsets() {
    let mut b = fs::read(std::env::current_exe().unwrap()).unwrap();
    inspect(&b).unwrap();
    let start = u64::from_le_bytes(b[32..40].try_into().unwrap()) as usize;
    let i = (start..b.len() - 56)
        .step_by(56)
        .find(|&i| b[i..i + 4] == 1u32.to_le_bytes())
        .unwrap();
    b[i + 4] |= 3;
    assert_eq!(inspect(&b), Err("writable executable segment"));
    b[32..40].fill(255);
    assert_eq!(inspect(&b), Err("invalid program header table"));
    for n in 0..64 {
        assert!(inspect(&b[..n]).is_err());
    }
}
