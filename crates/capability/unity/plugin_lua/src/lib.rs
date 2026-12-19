//! INPUT:  optional `[lua_plugin]` script paths, HostApiV0 and `Il2cppReady` lifecycle
//! OUTPUT:  `plugin_lua` capability compiling L1 Lua rules to native Rust hooks and optional L2 event VM
//! POS:    opt-in rapid-adaptation/prototyping capability; omitted from production kits unless selected
#![deny(unsafe_op_in_unsafe_fn)]

mod config;
mod lua_vm;

use config::{LuaPluginConfig, MAX_SCRIPT_BYTES};
use lua_vm::{LuaHook, LuaRule, LuaVm};
use rudroid_common::host_api::{HostApiV0, HOST_API_VERSION};
use rudroid_common::registry::RudroidModuleEvent;
use rudroid_common::{Kind, ModuleKind};
use rudroid_unity_common::{
    il2cpp::{Il2cpp, TYPE_STRING, TYPE_VOID},
    managed_hooks::{self, CallbackPhase, ManagedHookPlan, PatchSpec},
};
use std::ffi::{c_int, c_void, CStr, CString};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Mutex, OnceLock,
};

rudroid_common::declare_descriptor!(
    "plugin_lua",
    Kind::Runtime,
    package = None::<&str>,
    requires = Some("il2cpp_patch")
);

const TAG: &CStr = c"LUA_PLUGIN";

static HOST: OnceLock<HostApiV0> = OnceLock::new();
static CONFIG: OnceLock<LuaPluginConfig> = OnceLock::new();
static IL2CPP_BASE: AtomicUsize = AtomicUsize::new(0);
static ARMED: AtomicBool = AtomicBool::new(false);
static LIVE_VM: Mutex<Option<LuaVm>> = Mutex::new(None);

fn lock_vm() -> std::sync::MutexGuard<'static, Option<LuaVm>> {
    LIVE_VM.lock().unwrap_or_else(|e| e.into_inner())
}

fn read_script_bounded(path: &std::path::Path) -> Result<String, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut buf = Vec::new();
    file.take((MAX_SCRIPT_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if buf.len() > MAX_SCRIPT_BYTES {
        return Err(format!(
            "{}: exceeds max script size ({MAX_SCRIPT_BYTES} bytes)",
            path.display()
        ));
    }
    String::from_utf8(buf).map_err(|e| format!("{}: invalid UTF-8: {e}", path.display()))
}

fn install_l1_rule(api: Il2cpp, host: HostApiV0, rule: &LuaRule) -> Result<usize, String> {
    let assembly = CString::new(rule.assembly.as_bytes()).map_err(|_| "assembly contains NUL")?;
    let namespace =
        CString::new(rule.namespace.as_bytes()).map_err(|_| "namespace contains NUL")?;
    let class = CString::new(rule.class.as_bytes()).map_err(|_| "class contains NUL")?;
    let method = CString::new(rule.method.as_bytes()).map_err(|_| "method contains NUL")?;
    let field_name = rule
        .field_name
        .as_deref()
        .map(|s| CString::new(s.as_bytes()).map_err(|_| "field_name contains NUL"))
        .transpose()?;
    let src_field_name = rule
        .src_field_name
        .as_deref()
        .map(|s| CString::new(s.as_bytes()).map_err(|_| "src_field_name contains NUL"))
        .transpose()?;
    let fallback_string = rule
        .fallback_string
        .as_deref()
        .map(|s| CString::new(s.as_bytes()).map_err(|_| "fallback_string contains NUL"))
        .transpose()?;

    let needs_x_reg = matches!(
        rule.mode,
        managed_hooks::PatchMode::Scale
            | managed_hooks::PatchMode::Freeze
            | managed_hooks::PatchMode::TempOverride
            | managed_hooks::PatchMode::StringFallback
    );
    let object_register = if !needs_x_reg || rule.arg < 0 {
        0
    } else {
        let target_method = api
            .exact_image(&rule.assembly)
            .and_then(|img| api.class_from_name(img, &namespace, &class))
            .and_then(|cls| api.unique_method(cls, &method, rule.argc))
            .ok_or("method absent or overload ambiguous")?;
        managed_hooks::resolve_param_x_register(api, target_method, rule.arg)?
    };

    let spec = PatchSpec {
        assembly: &assembly,
        namespace: &namespace,
        class: &class,
        method: &method,
        argc: rule.argc,
        object_register,
        field_offset: rule.field_offset,
        field_name: field_name.as_deref(),
        source_offset: rule.src_field_offset,
        source_field_name: src_field_name.as_deref(),
        multiplier: rule.multiplier,
        value: rule.value,
        expected: rule.expected,
        restore_after_call: rule.restore_after_call,
        field_kind: rule.field_kind,
        match_string: rule.match_string.as_deref(),
        fallback_string: fallback_string.as_deref(),
        hfa_values: rule.hfa_values,
        hfa_param: (rule.arg >= 0).then_some(rule.arg as usize),
        label: Some(&rule.id),
        mode: rule.mode,
    };
    let plan = ManagedHookPlan::patch(api, &spec)?;
    // SAFETY: called during the quiescent pre-game `Il2cppReady` window; metadata and host stay pinned.
    unsafe { managed_hooks::install(plan, host) }
}

fn dispatch_scene_loaded(
    _user: usize,
    api: Il2cpp,
    phase: CallbackPhase,
    args: &[u64; 8],
    _result: u64,
) {
    if phase != CallbackPhase::After {
        return;
    }
    let name_ptr = args[0] as *mut c_void;
    if name_ptr.is_null() {
        return;
    }
    // SAFETY: `args[0]` is a callback-local rooted `System.String` parameter of `SceneManager.LoadScene`.
    let Some(units) = (unsafe { api.string_utf16(name_ptr, 256) }) else {
        return;
    };
    let scene_name = String::from_utf16_lossy(&units);
    let mut guard = lock_vm();
    let Some(vm) = guard.as_mut() else {
        return;
    };
    let refs = vm.state().on_scene_loaded.clone();
    for func_ref in refs {
        if let Err(err) = vm.call_ref(func_ref, Some(&scene_name), None) {
            if let Some(host) = HOST.get() {
                host.log_error(
                    TAG,
                    &format!("on_scene_loaded error (disabling Lua VM): {err}"),
                );
            }
            *guard = None;
            return;
        }
    }
}

fn dispatch_l2_hook(
    func_ref_u: usize,
    _api: Il2cpp,
    phase: CallbackPhase,
    _args: &[u64; 8],
    _result: u64,
) {
    let phase_str = match phase {
        CallbackPhase::Before => "before",
        CallbackPhase::After => "after",
    };
    let mut guard = lock_vm();
    let Some(vm) = guard.as_mut() else {
        return;
    };
    if let Err(err) = vm.call_ref(func_ref_u as i32, None, Some(phase_str)) {
        if let Some(host) = HOST.get() {
            host.log_error(TAG, &format!("unity.hook error (disabling Lua VM): {err}"));
        }
        *guard = None;
    }
}

fn install_scene_hook(api: Il2cpp, host: HostApiV0) -> Result<usize, String> {
    let image = api
        .exact_image("UnityEngine.CoreModule")
        .ok_or("UnityEngine.CoreModule unavailable")?;
    let class = api
        .class_from_name(image, c"UnityEngine.SceneManagement", c"SceneManager")
        .ok_or("UnityEngine.SceneManagement.SceneManager unavailable")?;
    // Prefer LoadScene(string, LoadSceneMode) (LoadSceneMode is IL2CPP_TYPE_VALUETYPE 0x11 enum
    // or I4 8), falling back to 1-arg LoadScene(string) if only that overload exists.
    let method = api
        .matching_method(class, c"LoadScene", true, &[(TYPE_STRING, false), (0x11, false)], TYPE_VOID)
        .or_else(|| {
            api.matching_method(class, c"LoadScene", true, &[(TYPE_STRING, false), (8, false)], TYPE_VOID)
        })
        .or_else(|| {
            api.matching_method(class, c"LoadScene", true, &[(TYPE_STRING, false)], TYPE_VOID)
        })
        .ok_or("SceneManager.LoadScene(string[, LoadSceneMode]) overload unavailable")?;
    let plan = ManagedHookPlan::callback_method(
        api,
        class,
        method,
        dispatch_scene_loaded,
        0,
        false,
        true,
    )?;
    // SAFETY: quiescent `Il2cppReady` window; metadata and host stay pinned.
    unsafe { managed_hooks::install(plan, host) }
}

fn install_l2_hook(api: Il2cpp, host: HostApiV0, hook: &LuaHook) -> Result<usize, String> {
    let assembly = CString::new(hook.assembly.as_bytes()).map_err(|_| "assembly contains NUL")?;
    let namespace =
        CString::new(hook.namespace.as_bytes()).map_err(|_| "namespace contains NUL")?;
    let class = CString::new(hook.class.as_bytes()).map_err(|_| "class contains NUL")?;
    let method = CString::new(hook.method.as_bytes()).map_err(|_| "method contains NUL")?;
    let plan = ManagedHookPlan::callback(
        api,
        &assembly,
        &namespace,
        &class,
        &method,
        hook.argc,
        dispatch_l2_hook,
        hook.func_ref as usize,
        hook.before,
        hook.after,
    )?;
    // SAFETY: quiescent `Il2cppReady` window; metadata and host stay pinned.
    unsafe { managed_hooks::install(plan, host) }
}

extern "C" fn on_il2cpp_mapped(event: Option<&RudroidModuleEvent>, _user: *mut c_void) {
    if let Some(event) = event {
        if event.kind == ModuleKind::Il2cpp as u32 {
            IL2CPP_BASE.store(event.base, Ordering::Release);
        }
    }
}

extern "C" fn on_il2cpp_ready(_event: Option<&RudroidModuleEvent>, _user: *mut c_void) {
    if ARMED.swap(true, Ordering::AcqRel) {
        return;
    }
    let (Some(host), Some(cfg)) = (HOST.get().copied(), CONFIG.get()) else {
        return;
    };
    let base = IL2CPP_BASE.load(Ordering::Acquire);
    if base == 0 {
        host.log_error(TAG, "IL2CPP base missing; Lua plugins skipped");
        return;
    }
    // SAFETY: module event identifies trusted process-pinned IL2CPP code and standard exports.
    let api = match unsafe { Il2cpp::bind(base, host.so_symbol, &[]) } {
        Ok(api) => api,
        Err(missing) => {
            host.log_error(TAG, &format!("IL2CPP binding failed: {missing:?}"));
            return;
        }
    };
    let mut vm = match LuaVm::open(host, cfg.memory_limit_bytes, cfg.instruction_limit) {
        Ok(vm) => vm,
        Err(reason) => {
            host.log_error(TAG, reason);
            return;
        }
    };
    for path in &cfg.scripts {
        let src = match read_script_bounded(path) {
            Ok(s) => s,
            Err(reason) => {
                host.log_error(TAG, &format!("failed to read script: {reason}"));
                return;
            }
        };
        let label = path.to_string_lossy();
        if let Err(err) = vm.run_chunk(&label, &src) {
            host.log_error(
                TAG,
                &format!("script `{label}` failed (disabling Lua plugins): {err}"),
            );
            return;
        }
    }

    // Run `on_ready` callbacks before deciding whether the Lua VM can be released.
    let ready_refs = vm.state().on_ready.clone();
    for func_ref in ready_refs {
        if let Err(err) = vm.call_ref(func_ref, None, None) {
            host.log_error(
                TAG,
                &format!("on_ready failed (disabling Lua plugins): {err}"),
            );
            return;
        }
    }

    // Compile all collected L1 declarative rules into pure native Rust ManagedHookPlans.
    let rules = vm.state().rules.clone();
    let mut installed_rules = 0usize;
    for rule in &rules {
        match install_l1_rule(api, host, rule) {
            Ok(slot) => {
                installed_rules += 1;
                host.log_line(TAG, &format!("L1 native rule `{}` installed slot={slot}", rule.id));
            }
            Err(reason) => {
                host.log_error(TAG, &format!("L1 rule `{}` rejected: {reason}", rule.id));
            }
        }
    }

    // Zero-overhead L1 release: drop Lua VM immediately if no L2 persistent hooks exist.
    if !vm.needs_persistent_vm() {
        let freed = vm.used_bytes();
        drop(vm);
        host.log_line(
            TAG,
            &format!(
                "L1-only Lua init complete: {installed_rules}/{} native rules active; Lua VM closed ({freed} bytes freed)",
                rules.len()
            ),
        );
        return;
    }

    // L2 persistent mode: install checked scene and method callbacks, then pin bounded VM.
    let mut active_l2 = 0usize;
    if !vm.state().on_scene_loaded.is_empty() {
        match install_scene_hook(api, host) {
            Ok(slot) => {
                active_l2 += 1;
                host.log_line(TAG, &format!("L2 SceneManager hook installed slot={slot}"));
            }
            Err(reason) => {
                host.log_error(TAG, &format!("L2 scene hook unavailable: {reason}"));
            }
        }
    }
    let hooks = vm.state().hooks.clone();
    for hook in &hooks {
        match install_l2_hook(api, host, hook) {
            Ok(slot) => {
                active_l2 += 1;
                host.log_line(
                    TAG,
                    &format!("L2 hook `{}.{}` installed slot={slot}", hook.class, hook.method),
                );
            }
            Err(reason) => {
                host.log_error(
                    TAG,
                    &format!("L2 hook `{}.{}` rejected: {reason}", hook.class, hook.method),
                );
            }
        }
    }

    if active_l2 == 0 {
        let freed = vm.used_bytes();
        drop(vm);
        host.log_line(
            TAG,
            &format!("no L2 hooks installed; Lua VM closed ({freed} bytes freed)"),
        );
        return;
    }
    let used = vm.used_bytes();
    vm.close_registration();
    *lock_vm() = Some(vm);
    host.log_line(
        TAG,
        &format!(
            "L2 Lua VM retained ({used} / {} bytes): {installed_rules} L1 rules, {active_l2} L2 hooks",
            cfg.memory_limit_bytes
        ),
    );
}

extern "C" fn on_stopping(_event: Option<&RudroidModuleEvent>, _user: *mut c_void) {
    managed_hooks::stop();
    *lock_vm() = None;
}

#[no_mangle]
pub extern "C" fn rudroid_plugin_init(api: Option<&'static HostApiV0>) -> c_int {
    let Some(api) = api else {
        return -1;
    };
    if api.abi_version != HOST_API_VERSION {
        return -2;
    }
    // Zero-VM fast path: when no Lua script is configured, subscribe to nothing and return 0.
    let Some(cfg) = LuaPluginConfig::from_host_api(api) else {
        return 0;
    };
    let _ = HOST.set(*api);
    let _ = CONFIG.set(cfg);
    if !api.on_module_loaded(ModuleKind::Il2cpp, on_il2cpp_mapped, std::ptr::null_mut())
        || !api.on_module_loaded(
            ModuleKind::Il2cppReady,
            on_il2cpp_ready,
            std::ptr::null_mut(),
        )
        || !api.on_module_loaded(
            ModuleKind::UnityStopping,
            on_stopping,
            std::ptr::null_mut(),
        )
    {
        return -3;
    }
    api.log_line(TAG, "Lua plugin capability armed for Il2cppReady");
    0
}

#[cfg(test)]
#[path = "../tests/unit/lib.rs"]
mod tests;
