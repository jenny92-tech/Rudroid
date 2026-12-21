//! SDL owns the renderer. The engine never holds graphics or window handles.
use rudroid_common::keyboard_overlay::{KeyboardFrame, KeyboardOverlay};

extern "C" {
    fn portkit_keyboard_set(frame: *const KeyboardFrame) -> i32;
}

extern "C" fn present(frame: Option<&KeyboardFrame>) -> bool {
    // SAFETY: the renderer copies the fixed-size frame before returning.
    // A null pointer explicitly dismisses and clears the frame.
    unsafe { portkit_keyboard_set(frame.map_or(std::ptr::null(), std::ptr::from_ref)) != 0 }
}

pub(super) static SERVICE: KeyboardOverlay = KeyboardOverlay { present };
