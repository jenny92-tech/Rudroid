//! INPUT: Vulkan feature and the MIT SDL2 native-window query.
//! OUTPUT: Private static archive for the Vulkan backend.
//! POS: NX Make and Unity compile the same SDL ABI boundary.
fn main() {
    if cfg!(feature = "sdl") {
        rudroid_native_build::build_linux_c(&rudroid_native_build::NativeSources {
            archive: Some("portkit_performance"),
            sources: &["../status_hud/metrics.c", "../status_hud/status_hud.c", "../status_hud/gles.c", "../soft_keyboard/overlay.c"],
            headers: &["../status_hud/metrics.h", "../status_hud/status_hud.h", "../status_hud/gles.h", "../soft_keyboard/overlay.h", "../soft_keyboard/glyphs.h", "../soft_keyboard/font.h"],
            extra_flags: &["-DPORTKIT_KEYBOARD", "-DPORTKIT_KEYBOARD_FONT", "-I/usr/include/freetype2"],
            link: &[],
        });
    }
    if cfg!(feature = "vulkan") && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        rudroid_native_build::build_linux_c(&rudroid_native_build::NativeSources {
            archive: Some("rudroid_sdl_wayland"),
            sources: &["../sdl_wayland/window.c", "../status_hud/wayland.c"],
            headers: &["../sdl_wayland/window.h", "../soft_keyboard/overlay.h"],
            extra_flags: &["-DPORTKIT_KEYBOARD"],
            link: &["SDL2", "dl"],
        });
    }
}
