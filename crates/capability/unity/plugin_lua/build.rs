//! INPUT:  vendored sandboxed Lua 5.4.7 C core and private C bridge
//! OUTPUT:  static hidden-visibility archive `librudroid_lua54.a`
//! POS:    compiles Lua 5.4.7 inside the fixed ARM64 Docker toolchain with zero external crate deps

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let lua_sources = [
        "vendor/lua-5.4.7/lapi.c",
        "vendor/lua-5.4.7/lauxlib.c",
        "vendor/lua-5.4.7/lbaselib.c",
        "vendor/lua-5.4.7/lcode.c",
        "vendor/lua-5.4.7/lcorolib.c",
        "vendor/lua-5.4.7/lctype.c",
        "vendor/lua-5.4.7/ldebug.c",
        "vendor/lua-5.4.7/ldo.c",
        "vendor/lua-5.4.7/ldump.c",
        "vendor/lua-5.4.7/lfunc.c",
        "vendor/lua-5.4.7/lgc.c",
        "vendor/lua-5.4.7/llex.c",
        "vendor/lua-5.4.7/lmathlib.c",
        "vendor/lua-5.4.7/lmem.c",
        "vendor/lua-5.4.7/lobject.c",
        "vendor/lua-5.4.7/lopcodes.c",
        "vendor/lua-5.4.7/lparser.c",
        "vendor/lua-5.4.7/lstate.c",
        "vendor/lua-5.4.7/lstring.c",
        "vendor/lua-5.4.7/lstrlib.c",
        "vendor/lua-5.4.7/ltable.c",
        "vendor/lua-5.4.7/ltablib.c",
        "vendor/lua-5.4.7/ltm.c",
        "vendor/lua-5.4.7/lundump.c",
        "vendor/lua-5.4.7/lutf8lib.c",
        "vendor/lua-5.4.7/lvm.c",
        "vendor/lua-5.4.7/lzio.c",
        "src/lua_bridge.c",
    ];
    let lua_headers = [
        "vendor/lua-5.4.7/lua.h",
        "vendor/lua-5.4.7/luaconf.h",
        "vendor/lua-5.4.7/lualib.h",
        "vendor/lua-5.4.7/lauxlib.h",
    ];
    let compiled = rudroid_native_build::build(&rudroid_native_build::NativeSources {
        archive: Some("rudroid_lua54"),
        sources: &lua_sources,
        headers: &lua_headers,
        extra_flags: &[
            "-Ivendor/lua-5.4.7",
            "-DLUA_COMPAT_5_3",
            "-Wno-unused-parameter",
            "-Wno-implicit-fallthrough",
            "-Wno-sign-compare",
            "-Wno-cast-function-type",
        ],
        link: &["m"],
    });
    if compiled {
        for sym in ["exp", "log", "log2", "pow"] {
            println!("cargo:rustc-cdylib-link-arg=-Wl,--wrap={sym}");
        }
    }
}
