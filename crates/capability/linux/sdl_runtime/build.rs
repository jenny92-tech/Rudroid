//! INPUT: Vulkan feature and the MIT SDL2 native-window query.
//! OUTPUT: Private static archive for the Vulkan backend.
//! POS: NX Make and Unity compile the same SDL ABI boundary.
fn main() {
    if cfg!(feature = "vulkan") && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        rudroid_native_build::build_linux_c(&rudroid_native_build::NativeSources {
            archive: Some("rudroid_sdl_wayland"),
            sources: &["../../../project/nx_loader/dm/linux/sdl_wayland/window.c"],
            headers: &["../../../project/nx_loader/dm/linux/sdl_wayland/window.h"],
            extra_flags: &[],
            link: &["SDL2"],
        });
    }
}
