// INPUT:  Shared Linux meminfo reader and the NX counter selector.
// OUTPUT: Fixed C ABI returning bytes, or one of two non-KiB-aligned errors.
// POS:    Standalone ARM64 Make binding, generated with the fixed Rust compiler.
#![no_std]
#[allow(dead_code, unused_attributes)]
#[path = "src/lib.rs"]
mod memory;

#[no_mangle]
pub extern "C" fn nx_meminfo_bytes(total: u32) -> u64 {
    let info = match memory::MemInfo::read_until(c"/proc/meminfo", None, |info| {
        if total == 0 {
            info.available.is_some()
        } else {
            info.total.is_some()
        }
    }) {
        Ok(info) => info,
        Err(memory::ReadError::Io(_)) => return u64::MAX,
        Err(memory::ReadError::TooLarge) => return u64::MAX - 1,
    };
    let counter = if total == 0 {
        info.available
    } else {
        info.total
    };
    counter
        .and_then(|kib| kib.checked_mul(1024))
        .unwrap_or(u64::MAX - 1)
}
