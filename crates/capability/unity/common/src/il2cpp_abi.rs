//! INPUT:  a Unity version string or a pinned IL2CPP image's `il2cpp_gchandle_*` exports
//! OUTPUT:  `GcHandleAbi` selected by Unity version family or read-only AArch64 export inspection
//! POS:    supports arbitrary Unity 5/2017-2023/6000 builds without hardcoded single-title whitelists
#![forbid(unsafe_code)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GcHandleAbi {
    /// Unity 5..2023.1 IL2CPP builds using 32-bit `uint32_t` (`kind | (index << 3)`) handles.
    U32,
    /// Unity 2023.2+ and Unity 6 (`6000.x`) IL2CPP builds using pointer-width `uintptr_t` handles.
    PointerWidth,
}

fn parse_unity_major_minor(version: &str) -> Option<(u32, u32)> {
    if version.is_empty() || version.as_bytes().contains(&0) {
        return None;
    }
    let mut parts = version.split('.');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next()?.parse().ok()?;
    let patch = parts.next()?;
    if !patch.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        return None;
    }
    Some((major, minor))
}

/// Select `GcHandleAbi` from any standard Unity `MAJOR.MINOR.PATCH...` build string.
/// Unity changed `Il2CppGCHandle` from `uint32_t` to `uintptr_t` in 2023.2 / Unity 6 (`6000.x`).
pub fn supported_gc_handle_abi(version: &str) -> Option<GcHandleAbi> {
    let (major, minor) = parse_unity_major_minor(version)?;
    if major >= 6000 || (major == 2023 && minor >= 2) {
        Some(GcHandleAbi::PointerWidth)
    } else if major == 5 || (2017..=2022).contains(&major) || (major == 2023 && minor < 2) {
        Some(GcHandleAbi::U32)
    } else {
        None
    }
}

pub fn require_gc_handle_abi(version: &str) -> Result<GcHandleAbi, String> {
    supported_gc_handle_abi(version).ok_or_else(|| {
        format!("unrecognized Unity version string for GC-handle ABI: {version}")
    })
}

/// True when an AArch64 instruction writes destination register `x0`/`w0` (clobbering arg0).
#[cfg(all(target_arch = "aarch64", target_os = "linux"))]
fn clobbers_x0(w: u32) -> bool {
    // Direct `bl` / `blr` calls clobber caller-saved `x0`.
    if (w & 0xfc00_0000) == 0x9400_0000 || (w & 0xffff_fc1f) == 0xd63f_0000 {
        return true;
    }
    if (w & 0x1f) != 0 {
        return false;
    }
    // Exclude branches/compares/stores whose low 5 bits are target/Rt rather than a written Rd:
    // B/BL/B.cond/CBZ/CBNZ/TBZ/TBNZ/RET/BR/STR/STP/CMP/TST.
    let op0 = (w >> 25) & 0xf;
    if matches!(op0, 0b1010 | 0b1011) {
        return false; // branches, system, exception generation
    }
    // Stores (bit 27=1, bit 25=0, bit 22=0 in load/store encodings)
    if (w & 0x0a00_0000) == 0x0800_0000 && (w & 0x0040_0000) == 0 {
        return false;
    }
    true
}

/// Read-only AArch64 instruction classifier for `il2cpp_gchandle_get_target` when
/// `Application.get_unityVersion` is stripped. Follows up to 2 direct `B` tail-call thunks
/// and checks whether the target decodes 32-bit `w0` (`U32`) or 64-bit `x0` (`PointerWidth`).
#[cfg(all(target_arch = "aarch64", target_os = "linux"))]
fn classify_aarch64_gchandle_target(words: &[u32]) -> Option<GcHandleAbi> {
    let mut u32_hits = 0u32;
    let mut ptr_hits = 0u32;
    for &w in words {
        // U32: `and w*, w0, #imm` (0x1200_0000), `lsr/ubfx w*, w0, #3, ...` (0x5303_0000),
        // or `mov w*, w0` (`orr w*, wzr, w0`, 0x2a00_03e0).
        if (w & 0xff80_03e0) == 0x1200_0000
            || (w & 0xffff_03e0) == 0x5303_0000
            || (w & 0xffff_ffe0) == 0x2a00_03e0
        {
            u32_hits += 1;
        }
        // PointerWidth: `and/bic x*, x0, #imm` (0x9200_0000), `lsr/ubfx x*, x0, ...` (0xd340_0000),
        // `cbz/cbnz x0` (0xb400_0000 / 0xb500_0000), `ldr x*, [x0, ...]` (0xf940_0000),
        // or `mov x*, x0` (`orr x*, xzr, x0`, 0xaa00_03e0).
        if (w & 0xff80_03e0) == 0x9200_0000
            || (w & 0xffc0_03e0) == 0xd340_0000
            || (w & 0xfe00_001f) == 0xb400_0000
            || (w & 0xffc0_03e0) == 0xf940_0000
            || (w & 0xffff_ffe0) == 0xaa00_03e0
        {
            ptr_hits += 1;
        }
        // Stop scanning at `ret` or once arg0 (`x0`/`w0`) has been clobbered.
        if w == 0xd65f_03c0 || clobbers_x0(w) {
            break;
        }
    }
    match (u32_hits > 0, ptr_hits > 0) {
        (true, false) => Some(GcHandleAbi::U32),
        (false, true) => Some(GcHandleAbi::PointerWidth),
        _ => None,
    }
}

#[cfg(all(target_arch = "aarch64", target_os = "linux"))]
fn follow_direct_branch(pc: usize, word: u32) -> Option<usize> {
    if (word & 0xfc00_0000) != 0x1400_0000 {
        return None;
    }
    let imm26 = ((word & 0x03ff_ffff) as i32) << 6 >> 6;
    let delta = (imm26 as isize).checked_mul(4)?;
    pc.checked_add_signed(delta)
}

/// Cold read-only discovery when `Application.get_unityVersion` is stripped.
/// Reads guest code via kernel `/proc/self/mem` (never dereferences raw pointers) and
/// classifies `il2cpp_gchandle_get_target` by its 32-bit `w0` vs 64-bit `x0` register usage.
pub(crate) fn stripped_gc_handle_abi(
    base: usize,
    exports: [Option<usize>; 3],
) -> Option<GcHandleAbi> {
    #[cfg(all(target_arch = "aarch64", target_os = "linux"))]
    {
        if base == 0 || base % 4 != 0 {
            return None;
        }
        let [Some(_new), Some(mut target), Some(_free)] = exports else {
            return None;
        };
        let memory = rudroid_common::mapped_memory::MappedMemory::open().ok()?;
        let mut bytes = [0u8; 64];
        for _ in 0..3 {
            if target == 0 || target % 4 != 0 || target.checked_add(bytes.len()).is_none() {
                return None;
            }
            memory.read_exact(target, &mut bytes).ok()?;
            let words: [u32; 16] = std::array::from_fn(|i| {
                u32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap())
            });
            if let Some(next) = follow_direct_branch(target, words[0]) {
                target = next;
                continue;
            }
            return classify_aarch64_gchandle_target(&words);
        }
        None
    }
    #[cfg(not(all(target_arch = "aarch64", target_os = "linux")))]
    {
        let _ = (base, exports);
        None
    }
}

#[cfg(test)]
#[path = "../tests/unit/il2cpp_abi.rs"]
mod tests;
