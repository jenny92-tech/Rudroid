//! INPUT:  sandboxed Lua 5.4.7 VM, bounded allocator, instruction budget and L1/L2 APIs
//! OUTPUT:  regression proof of L1 VM release, sandbox blocks, OOM/loop guards and L2 callbacks
//! POS:    verifies plugin_lua runtime guarantees on ARM64 Linux without needing a game APK

use super::*;
use rudroid_common::host_api::ConfigGetStringFn;
use rudroid_common::registry::HostStr;
use std::ffi::{c_char, c_int};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

extern "C" fn noop_log(_: HostStr<'_>, _: HostStr<'_>) {}
extern "C" fn stub_bool(_: HostStr<'_>, fallback: c_int) -> c_int {
    fallback
}
extern "C" fn stub_i64(_: HostStr<'_>, fallback: i64) -> i64 {
    fallback
}
extern "C" fn stub_array_size(_: HostStr<'_>) -> u32 {
    0
}
unsafe extern "C" fn stub_string(
    _: HostStr<'_>,
    _: HostStr<'_>,
    out: *mut c_char,
    cap: u32,
) -> c_int {
    if !out.is_null() && cap > 0 {
        unsafe { *out = 0 };
    }
    0
}

fn test_host() -> HostApiV0 {
    let mut h = HostApiV0::stubbed();
    h.log = noop_log;
    h.config_get_bool = stub_bool;
    h.config_get_i64 = stub_i64;
    h.config_array_size = stub_array_size;
    // SAFETY: `stub_string` writes at most 1 NUL byte within `cap` and returns 0 (absent).
    h.config_get_string = unsafe { ConfigGetStringFn::new(stub_string) };
    h
}

#[test]
fn unconfigured_host_creates_no_config_and_subscribes_nothing() {
    let host = test_host();
    assert!(LuaPluginConfig::from_host_api(&host).is_none());
    assert_eq!(rudroid_plugin_init(Some(Box::leak(Box::new(host)))), 0);
}

#[test]
fn relative_script_paths_reject_parent_traversal() {
    let base = std::path::Path::new("/port/game");
    assert_eq!(
        config::resolve_script_path("plugins/adapt.lua", Some(base)),
        Some(std::path::PathBuf::from("/port/game/plugins/adapt.lua"))
    );
    assert_eq!(
        config::resolve_script_path("../escape.lua", Some(base)),
        None
    );
    assert_eq!(
        config::resolve_script_path("/abs/adapt.lua", Some(base)),
        Some(std::path::PathBuf::from("/abs/adapt.lua"))
    );
}

#[cfg(all(target_arch = "aarch64", target_os = "linux", target_env = "gnu"))]
#[test]
fn l1_script_compiles_rules_runs_on_ready_and_releases_vm() {
    let fps = Arc::new(AtomicU32::new(90));
    let mut vm = LuaVm::open(test_host(), 512 * 1024, 100_000).unwrap();
    vm.state_mut().override_fps_for_test = Some(Arc::clone(&fps));

    let script = r#"
        local unity = require("rudroid.unity")
        local graphics = require("rudroid.graphics")
        local xlua = require("rudroid.xlua")

        assert(not xlua.available())

        unity.on_ready(function()
            graphics.set_target_fps(60)
        end)

        unity.rule {
            namespace = "UnityStandardAssets.ImageEffects",
            class = "BloomOptimized",
            method = "OnRenderImage",
            argc = 2,
            field = "blurIterations",
            expected = 2,
            value = 1,
            restore_after_call = true,
        }

        unity.rule {
            assembly = "UnityEngine.CoreModule",
            namespace = "UnityEngine",
            class = "Shader",
            method = "Find",
            argc = 1,
            arg = 0,
            match_string = "Hidden/Internal-Colored",
            fallback_string = "Sprites/Default",
        }

        unity.rule {
            assembly = "UnityEngine.CoreModule",
            namespace = "UnityEngine",
            class = "Camera",
            method = "set_rect",
            argc = 1,
            hfa = { 0.0, 0.0, 1.0, 1.0 },
        }
    "#;
    vm.run_chunk("l1_test.lua", script).unwrap();
    assert!(vm.used_bytes() > 0 && vm.used_bytes() < 512 * 1024);
    assert!(!vm.needs_persistent_vm());
    assert_eq!(vm.state().rules.len(), 3);

    let r0 = &vm.state().rules[0];
    assert_eq!(r0.mode, managed_hooks::PatchMode::TempOverride);
    assert_eq!(r0.field_name.as_deref(), Some("blurIterations"));
    assert_eq!(r0.expected, Some(2.0));
    assert_eq!(r0.value, 1.0);
    assert!(r0.restore_after_call);

    let r1 = &vm.state().rules[1];
    assert_eq!(r1.mode, managed_hooks::PatchMode::StringFallback);
    assert_eq!(r1.match_string.as_deref(), Some("Hidden/Internal-Colored"));
    assert_eq!(r1.fallback_string.as_deref(), Some("Sprites/Default"));

    let r2 = &vm.state().rules[2];
    assert_eq!(r2.mode, managed_hooks::PatchMode::SetHfa);
    assert_eq!(r2.hfa_values, Some(([0.0, 0.0, 1.0, 1.0], 4)));

    // Run on_ready and verify target_fps updated, then drop VM (L1 release).
    let ready = vm.state().on_ready.clone();
    for r in ready {
        vm.call_ref(r, None, None).unwrap();
    }
    assert_eq!(fps.load(Ordering::Acquire), 60);
    drop(vm);
}

#[cfg(all(target_arch = "aarch64", target_os = "linux", target_env = "gnu"))]
#[test]
fn l2_scene_callback_updates_fps_per_scene() {
    let fps = Arc::new(AtomicU32::new(90));
    let mut vm = LuaVm::open(test_host(), 512 * 1024, 100_000).unwrap();
    vm.state_mut().override_fps_for_test = Some(Arc::clone(&fps));

    let script = r#"
        local unity = require("rudroid.unity")
        local graphics = require("rudroid.graphics")
        unity.on_scene_loaded(function(scene)
            if scene.name == "MainMenu" then
                graphics.set_target_fps(30)
            else
                graphics.set_target_fps(60)
            end
        end)
    "#;
    vm.run_chunk("scene.lua", script).unwrap();
    assert!(vm.needs_persistent_vm());
    let cb = vm.state().on_scene_loaded[0];
    vm.call_ref(cb, Some("MainMenu"), None).unwrap();
    assert_eq!(fps.load(Ordering::Acquire), 30);
    vm.call_ref(cb, Some("Battle_01"), None).unwrap();
    assert_eq!(fps.load(Ordering::Acquire), 60);
}

#[cfg(all(target_arch = "aarch64", target_os = "linux", target_env = "gnu"))]
#[test]
fn sandbox_blocks_dangerous_globals_oom_and_infinite_loops() {
    let mut vm = LuaVm::open(test_host(), 256 * 1024, 20_000).unwrap();

    // 1. Dangerous globals and foreign modules are unavailable.
    vm.run_chunk(
        "sandbox.lua",
        r#"
        assert(io == nil)
        assert(os == nil)
        assert(debug == nil)
        assert(dofile == nil)
        assert(loadfile == nil)
        assert(load == nil)
        local ok = pcall(require, "os")
        assert(not ok)
        "#,
    )
    .unwrap();

    // 2. Infinite loop hits instruction budget cleanly without hanging.
    let err = vm
        .run_chunk("loop.lua", "while true do end")
        .expect_err("infinite loop must fail");
    assert!(err.contains("instruction budget"), "got: {err}");

    // 3. Memory bomb hits bounded allocator cleanly without crashing.
    let oom = vm
        .run_chunk(
            "oom.lua",
            r#"
            local t = {}
            for i = 1, 10000 do
                t[i] = string.rep("A", 1024)
            end
            "#,
        )
        .expect_err("memory bomb must fail");
    assert!(!oom.is_empty());

    // 4. pcall() loop cannot bypass instruction budget.
    let bypass = vm
        .run_chunk(
            "pcall_loop.lua",
            "while true do pcall(function() while true do end end) end",
        )
        .expect_err("pcall infinite loop must hit sticky budget");
    assert!(bypass.contains("instruction budget"), "got: {bypass}");
}

#[cfg(all(target_arch = "aarch64", target_os = "linux", target_env = "gnu"))]
#[test]
fn print_any_type_numeric_field_oom_call_ref_and_late_registration_are_safe() {
    let mut vm = LuaVm::open(test_host(), 256 * 1024, 50_000).unwrap();
    vm.run_chunk(
        "usability.lua",
        r#"
        local unity = require("rudroid.unity")
        print(true, nil, 42, "ok")
        unity.rule {
            class = "Enemy",
            method = "Update",
            field = 44,
            mult = 0.5,
        }
        unity.on_scene_loaded(function(scene)
            -- Late registration after init must fail cleanly
            local ok = pcall(function()
                unity.rule { class = "Late", method = "Run" }
            end)
            assert(not ok, "late unity.rule must be rejected")
        end)
        "#,
    )
    .unwrap();
    assert_eq!(vm.state().rules.len(), 1);
    assert_eq!(vm.state().rules[0].field_name, None);
    assert_eq!(vm.state().rules[0].field_offset, Some(44));
    assert_eq!(vm.state().rules[0].mode, managed_hooks::PatchMode::Scale);
    assert!(vm.state().logs.iter().any(|l| l.contains("true\tnil\t42\tok")));

    vm.close_registration();
    let cb = vm.state().on_scene_loaded[0];
    vm.call_ref(cb, Some("Level1"), None).unwrap();

    // Exhaust nearly all memory and ensure `call_ref` returns Err cleanly instead of calling abort().
    let _ = vm.run_chunk(
        "fill.lua",
        "G = {}; for i = 1, 2000 do G[i] = string.rep('X', 512) end",
    );
    let _ = vm.call_ref(cb, Some("VeryLongSceneNameForOomCheck"), None);
}
