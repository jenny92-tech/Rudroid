//! INPUT:  private items of `src/il2cpp_abi.rs` via `super`
//! OUTPUT:  tests verifying general Unity version ABI selection and AArch64 stripped-export classification
//! POS:    keeps test bodies out of `src/il2cpp_abi.rs`; declared there with `#[path]`
use super::*;

#[test]
fn unity_6_and_2023_2_plus_select_pointer_width() {
    for version in [
        "6000.0.58f1",
        "6000.0.61f1",
        "6000.0.59f1",
        "6000.0.61f1c1",
        "6000.1.0b2",
        "6000.2.10f1",
        "2023.2.0f1",
        "2023.3.1f1",
    ] {
        assert_eq!(
            require_gc_handle_abi(version),
            Ok(GcHandleAbi::PointerWidth),
            "{version}"
        );
    }
}

#[test]
fn unity_5_through_2023_1_select_u32() {
    for version in [
        "5.6.7f1",
        "2018.4.36f1",
        "2019.4.40f1",
        "2020.2.2f1",
        "2020.3.48f1",
        "2021.3.14f1c1",
        "2021.3.56f2",
        "2022.3.18f1",
        "2022.3.62f2",
        "2022.3.62f2c1",
        "2023.1.20f1",
    ] {
        assert_eq!(require_gc_handle_abi(version), Ok(GcHandleAbi::U32), "{version}");
    }
}

#[test]
fn malformed_or_unknown_versions_are_rejected() {
    for version in [
        "",
        "6000",
        "6000.0",
        "6000.0.61f1\0",
        "2022.3.62f2\0",
        "abc.def.1",
        "1.0.0f1",
    ] {
        assert!(require_gc_handle_abi(version).is_err(), "{version}");
    }
}

#[cfg(all(target_arch = "aarch64", target_os = "linux"))]
#[test]
fn stripped_probe_follows_thunk_and_distinguishes_u32_and_pointer_width() {
    // 1. U32 thunk -> `and w8, w0, #7; lsr w9, w0, #3; ret`
    let mut u32_code = [0xd503_201fu32; 32];
    u32_code[0] = 0x1400_0008; // B +32 bytes (to index 8)
    u32_code[8] = 0x1200_0808; // and w8, w0, #7
    u32_code[9] = 0x5303_7c09; // lsr w9, w0, #3
    u32_code[10] = 0xd65f_03c0; // ret
    let base = u32_code.as_ptr() as usize;
    assert_eq!(
        stripped_gc_handle_abi(base, [Some(base), Some(base), Some(base)]),
        Some(GcHandleAbi::U32)
    );

    // 2. PointerWidth thunk -> `cbz x0, +12; and x8, x0, #-8; ldr x0, [x8]; ret`
    let mut ptr_code = [0xd503_201fu32; 32];
    ptr_code[0] = 0x1400_0008; // B +32 bytes (to index 8)
    ptr_code[8] = 0xb400_0060; // cbz x0, +12
    ptr_code[9] = 0x927d_f008; // and x8, x0, #-8
    ptr_code[10] = 0xd65f_03c0; // ret
    let base2 = ptr_code.as_ptr() as usize;
    assert_eq!(
        stripped_gc_handle_abi(base2, [Some(base2), Some(base2), Some(base2)]),
        Some(GcHandleAbi::PointerWidth)
    );

    // 3. U32 using ONLY `lsr w9, w0, #3` followed by `ldr x0, [x8]; cbz x0, +8; ret`
    //    must classify as U32 (not PointerWidth) and stop scanning after x0 is clobbered.
    let mut u32_lsr_only = [0xd503_201fu32; 16];
    u32_lsr_only[0] = 0x5303_7c09; // lsr w9, w0, #3
    u32_lsr_only[1] = 0xf940_0100; // ldr x0, [x8]  (clobbers x0 with return value!)
    u32_lsr_only[2] = 0xb400_0040; // cbz x0, +8    (must NOT count as PointerWidth!)
    u32_lsr_only[3] = 0xd65f_03c0; // ret
    let base3 = u32_lsr_only.as_ptr() as usize;
    assert_eq!(
        stripped_gc_handle_abi(base3, [Some(base3), Some(base3), Some(base3)]),
        Some(GcHandleAbi::U32)
    );

    // 4. Missing export returns None.
    assert_eq!(stripped_gc_handle_abi(base, [Some(base), None, Some(base)]), None);
}

#[test]
fn unavailable_or_overflowing_native_memory_has_no_abi() {
    for base in [0, 1, 4, usize::MAX - 3] {
        let exports = [0x8443c4usize, 0x844404, 0x84444c]
            .map(|offset| base.checked_add(offset));
        assert_eq!(stripped_gc_handle_abi(base, exports), None);
    }
}
