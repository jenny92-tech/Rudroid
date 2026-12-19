//! A synchronous, copy-only presentation boundary. No JNI handles or borrowed
//! pointers survive the call. Absence means the host cannot show a keyboard.
use crate::host_api::ServiceContract;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct KeyboardFrame {
    pub focus: u8,
    pub page: u8, // lower, upper, combined digits and symbols
    pub undo: u8,
    pub masked: u8,
    pub preview: [u8; 40],
    pub cells: [u8; 40],
    pub edges: [u8; 7],
}

#[repr(C)]
pub struct KeyboardOverlay {
    pub present: extern "C" fn(Option<&KeyboardFrame>) -> bool,
}

// SAFETY: immutable, process-pinned callback with a shared C frame layout.
// None dismisses the current overlay. The caller owns all frame storage.
unsafe impl ServiceContract for KeyboardOverlay {
    const NAME: &'static std::ffi::CStr = c"rudroid.keyboard.overlay";
    const ABI_VERSION: u32 = 1;
}
