//! INPUT:  C bridge `lua_bridge.c` and sandboxed Lua 5.4.7 scripts
//! OUTPUT:  safe `LuaVm` owner collecting L1 native `LuaRule` specs and L2 callback refs
//! POS:    sole unsafe FFI boundary to Lua 5.4; dropping `LuaVm` releases 100% of Lua memory
#![deny(unsafe_op_in_unsafe_fn)]

use rudroid_common::host_api::HostApiV0;
use rudroid_unity_common::{
    managed_hooks::{FieldKind, PatchMode},
    runtime_control,
};
use std::ffi::{c_char, c_void, CStr, CString};

#[derive(Debug, Clone)]
pub struct LuaRule {
    pub id: String,
    pub assembly: String,
    pub namespace: String,
    pub class: String,
    pub method: String,
    pub argc: u32,
    pub arg: i32,
    pub mode: PatchMode,
    pub field_name: Option<String>,
    pub field_offset: Option<usize>,
    pub src_field_name: Option<String>,
    pub src_field_offset: Option<usize>,
    pub field_kind: FieldKind,
    pub value: f64,
    pub multiplier: f64,
    pub expected: Option<f64>,
    pub restore_after_call: bool,
    pub match_string: Option<String>,
    pub fallback_string: Option<String>,
    pub hfa_values: Option<([f32; 4], usize)>,
}

#[derive(Debug, Clone)]
pub struct LuaHook {
    pub assembly: String,
    pub namespace: String,
    pub class: String,
    pub method: String,
    pub argc: u32,
    pub before: bool,
    pub after: bool,
    pub func_ref: i32,
}

#[repr(C)]
struct RudroidLuaRuleC {
    id: *const c_char,
    assembly: *const c_char,
    ns: *const c_char,
    class_name: *const c_char,
    method: *const c_char,
    argc: i32,
    arg: i32,
    mode: *const c_char,
    field_name: *const c_char,
    field_offset: i64,
    src_field_name: *const c_char,
    src_field_offset: i64,
    field_type: *const c_char,
    value: f64,
    multiplier: f64,
    expected: f64,
    has_expected: i32,
    restore_after_call: i32,
    match_string: *const c_char,
    fallback_string: *const c_char,
    hfa_values: [f32; 4],
    hfa_len: i32,
}

#[repr(C)]
struct RudroidLuaHookC {
    assembly: *const c_char,
    ns: *const c_char,
    class_name: *const c_char,
    method: *const c_char,
    argc: i32,
    before: i32,
    after: i32,
    func_ref: i32,
}

#[repr(C)]
struct RudroidLuaHostCallbacks {
    user: *mut c_void,
    log_info: Option<unsafe extern "C" fn(*mut c_void, *const c_char)>,
    log_error: Option<unsafe extern "C" fn(*mut c_void, *const c_char)>,
    set_target_fps: Option<unsafe extern "C" fn(*mut c_void, u32) -> i32>,
    get_target_fps: Option<unsafe extern "C" fn(*mut c_void, *mut u32) -> i32>,
    register_rule: Option<
        unsafe extern "C" fn(*mut c_void, *const RudroidLuaRuleC, *mut c_char, usize) -> i32,
    >,
    register_on_ready: Option<unsafe extern "C" fn(*mut c_void, i32) -> i32>,
    register_on_scene_loaded: Option<unsafe extern "C" fn(*mut c_void, i32) -> i32>,
    register_hook: Option<
        unsafe extern "C" fn(*mut c_void, *const RudroidLuaHookC, *mut c_char, usize) -> i32,
    >,
}

#[repr(C)]
struct RudroidLuaVmOpaque {
    _private: [u8; 0],
}

#[cfg(all(target_arch = "aarch64", target_os = "linux", target_env = "gnu"))]
extern "C" {
    fn rudroid_lua_open(
        max_bytes: usize,
        host: *const RudroidLuaHostCallbacks,
    ) -> *mut RudroidLuaVmOpaque;
    fn rudroid_lua_close(vm: *mut RudroidLuaVmOpaque);
    fn rudroid_lua_used_bytes(vm: *const RudroidLuaVmOpaque) -> usize;
    fn rudroid_lua_run_chunk(
        vm: *mut RudroidLuaVmOpaque,
        chunk_name: *const c_char,
        src: *const c_char,
        src_len: usize,
        max_instructions: i32,
        err_buf: *mut c_char,
        err_cap: usize,
    ) -> i32;
    fn rudroid_lua_call_ref(
        vm: *mut RudroidLuaVmOpaque,
        func_ref: i32,
        scene_name: *const c_char,
        phase_str: *const c_char,
        max_instructions: i32,
        err_buf: *mut c_char,
        err_cap: usize,
    ) -> i32;
}

pub struct HostState {
    pub host: HostApiV0,
    pub rules: Vec<LuaRule>,
    pub on_ready: Vec<i32>,
    pub on_scene_loaded: Vec<i32>,
    pub hooks: Vec<LuaHook>,
    pub logs: Vec<String>,
    pub registration_closed: bool,
    pub override_fps_for_test: Option<std::sync::Arc<std::sync::atomic::AtomicU32>>,
}

impl HostState {
    fn new(host: HostApiV0) -> Self {
        Self {
            host,
            rules: Vec::new(),
            on_ready: Vec::new(),
            on_scene_loaded: Vec::new(),
            hooks: Vec::new(),
            logs: Vec::new(),
            registration_closed: false,
            override_fps_for_test: None,
        }
    }
}

unsafe fn cstr_to_string(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: lua_bridge.c passes valid NUL-terminated strings for the duration of the callback.
    unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned()
}

unsafe fn write_c_err(buf: *mut c_char, cap: usize, msg: &str) {
    if buf.is_null() || cap == 0 {
        return;
    }
    let bytes = msg.as_bytes();
    let len = bytes.len().min(cap - 1);
    // SAFETY: caller provides a writable `cap`-byte buffer.
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf.cast::<u8>(), len);
        *buf.add(len) = 0;
    }
}

unsafe extern "C" fn cb_log_info(user: *mut c_void, msg: *const c_char) {
    if user.is_null() {
        return;
    }
    // SAFETY: `user` is the pinned Box<HostState> owned by LuaVm for its full lifetime.
    let state = unsafe { &mut *(user as *mut HostState) };
    let text = unsafe { cstr_to_string(msg) };
    state.host.log_line(c"LUA", &text);
    if state.logs.len() < 64 {
        state.logs.push(text);
    }
}

unsafe extern "C" fn cb_log_error(user: *mut c_void, msg: *const c_char) {
    if user.is_null() {
        return;
    }
    // SAFETY: pinned Box<HostState> owned by LuaVm.
    let state = unsafe { &mut *(user as *mut HostState) };
    let text = unsafe { cstr_to_string(msg) };
    state.host.log_error(c"LUA", &text);
    if state.logs.len() < 64 {
        state.logs.push(format!("ERR: {text}"));
    }
}

unsafe extern "C" fn cb_set_target_fps(user: *mut c_void, fps: u32) -> i32 {
    if user.is_null() {
        return -1;
    }
    // SAFETY: pinned Box<HostState> owned by LuaVm.
    let state = unsafe { &mut *(user as *mut HostState) };
    if let Some(ref test_fps) = state.override_fps_for_test {
        test_fps.store(fps, std::sync::atomic::Ordering::Release);
        return 0;
    }
    match runtime_control::set_target_fps(&state.host, fps) {
        Ok(()) => 0,
        Err(_) => -1,
    }
}

unsafe extern "C" fn cb_get_target_fps(user: *mut c_void, out_fps: *mut u32) -> i32 {
    if user.is_null() || out_fps.is_null() {
        return -1;
    }
    // SAFETY: pinned Box<HostState> owned by LuaVm and valid out pointer.
    let state = unsafe { &mut *(user as *mut HostState) };
    if let Some(ref test_fps) = state.override_fps_for_test {
        unsafe { *out_fps = test_fps.load(std::sync::atomic::Ordering::Acquire) };
        return 0;
    }
    match runtime_control::get_target_fps(&state.host) {
        Some(fps) => {
            unsafe { *out_fps = fps };
            0
        }
        None => -1,
    }
}

unsafe extern "C" fn cb_register_rule(
    user: *mut c_void,
    raw: *const RudroidLuaRuleC,
    err: *mut c_char,
    err_cap: usize,
) -> i32 {
    if user.is_null() || raw.is_null() {
        unsafe { write_c_err(err, err_cap, "null rule payload") };
        return -1;
    }
    // SAFETY: owned raw HostState pointer alive until after `rudroid_lua_close`.
    let state = unsafe { &mut *(user as *mut HostState) };
    if state.registration_closed {
        unsafe { write_c_err(err, err_cap, "unity.rule can only be called during init") };
        return -1;
    }
    let r = unsafe { &*raw };
    let class = unsafe { cstr_to_string(r.class_name) };
    let method = unsafe { cstr_to_string(r.method) };
    if class.is_empty() || method.is_empty() {
        unsafe { write_c_err(err, err_cap, "class and method are required") };
        return -1;
    }
    if !(0..=6).contains(&r.argc) || !(-1..=6).contains(&r.arg) {
        unsafe { write_c_err(err, err_cap, "argc (0..=6) or arg (-1..=6) out of range") };
        return -1;
    }
    let mode_str = unsafe { cstr_to_string(r.mode) };
    let mode = match mode_str.as_str() {
        "scale" => PatchMode::Scale,
        "freeze" => PatchMode::Freeze,
        "force_return" => PatchMode::ForceReturn,
        "trace" => PatchMode::Trace,
        "bypass" => PatchMode::Bypass,
        "temp_override" => PatchMode::TempOverride,
        "string_fallback" => PatchMode::StringFallback,
        "set_hfa" => PatchMode::SetHfa,
        _ => {
            unsafe { write_c_err(err, err_cap, "unknown rule mode") };
            return -1;
        }
    };
    let field_name = unsafe { cstr_to_string(r.field_name) };
    let src_field_name = unsafe { cstr_to_string(r.src_field_name) };
    let field_type = unsafe { cstr_to_string(r.field_type) };
    let field_kind = match field_type.as_str() {
        "i32" => FieldKind::I32,
        "f32" => FieldKind::F32,
        "bool" => FieldKind::Bool,
        _ => FieldKind::Auto,
    };
    let match_string = unsafe { cstr_to_string(r.match_string) };
    let fallback_string = unsafe { cstr_to_string(r.fallback_string) };
    let id_raw = unsafe { cstr_to_string(r.id) };
    let id = if id_raw.is_empty() {
        format!("lua_rule.{}", state.rules.len())
    } else {
        id_raw
    };
    let assembly_raw = unsafe { cstr_to_string(r.assembly) };
    let assembly = if assembly_raw.is_empty() {
        "Assembly-CSharp".to_owned()
    } else {
        assembly_raw
    };
    state.rules.push(LuaRule {
        id,
        assembly,
        namespace: unsafe { cstr_to_string(r.ns) },
        class,
        method,
        argc: r.argc as u32,
        arg: r.arg,
        mode,
        field_name: (!field_name.is_empty()).then_some(field_name),
        field_offset: usize::try_from(r.field_offset).ok(),
        src_field_name: (!src_field_name.is_empty()).then_some(src_field_name),
        src_field_offset: usize::try_from(r.src_field_offset).ok(),
        field_kind,
        value: r.value,
        multiplier: r.multiplier,
        expected: (r.has_expected != 0).then_some(r.expected),
        restore_after_call: r.restore_after_call != 0,
        match_string: (!match_string.is_empty()).then_some(match_string),
        fallback_string: (!fallback_string.is_empty()).then_some(fallback_string),
        hfa_values: (1..=4)
            .contains(&r.hfa_len)
            .then_some((r.hfa_values, r.hfa_len as usize)),
    });
    0
}

unsafe extern "C" fn cb_register_on_ready(user: *mut c_void, func_ref: i32) -> i32 {
    if user.is_null() {
        return -1;
    }
    let state = unsafe { &mut *(user as *mut HostState) };
    if state.registration_closed || state.on_ready.len() >= 32 {
        return -1;
    }
    state.on_ready.push(func_ref);
    0
}

unsafe extern "C" fn cb_register_on_scene_loaded(user: *mut c_void, func_ref: i32) -> i32 {
    if user.is_null() {
        return -1;
    }
    let state = unsafe { &mut *(user as *mut HostState) };
    if state.registration_closed || state.on_scene_loaded.len() >= 32 {
        return -1;
    }
    state.on_scene_loaded.push(func_ref);
    0
}

unsafe extern "C" fn cb_register_hook(
    user: *mut c_void,
    raw: *const RudroidLuaHookC,
    err: *mut c_char,
    err_cap: usize,
) -> i32 {
    if user.is_null() || raw.is_null() {
        unsafe { write_c_err(err, err_cap, "null hook payload") };
        return -1;
    }
    let state = unsafe { &mut *(user as *mut HostState) };
    if state.registration_closed {
        unsafe { write_c_err(err, err_cap, "unity.hook can only be called during init") };
        return -1;
    }
    if state.hooks.len() >= 16 {
        unsafe { write_c_err(err, err_cap, "too many lua hooks (max 16)") };
        return -1;
    }
    let h = unsafe { &*raw };
    let class = unsafe { cstr_to_string(h.class_name) };
    let method = unsafe { cstr_to_string(h.method) };
    if class.is_empty() || method.is_empty() || !(0..=6).contains(&h.argc) {
        unsafe { write_c_err(err, err_cap, "invalid hook class/method/argc") };
        return -1;
    }
    let assembly_raw = unsafe { cstr_to_string(h.assembly) };
    let assembly = if assembly_raw.is_empty() {
        "Assembly-CSharp".to_owned()
    } else {
        assembly_raw
    };
    state.hooks.push(LuaHook {
        assembly,
        namespace: unsafe { cstr_to_string(h.ns) },
        class,
        method,
        argc: h.argc as u32,
        before: h.before != 0,
        after: h.after != 0,
        func_ref: h.func_ref,
    });
    0
}

pub struct LuaVm {
    raw: *mut RudroidLuaVmOpaque,
    /// Raw heap-allocated `HostState` owned by `LuaVm` (never wrapped in `Box` while C holds the
    /// pointer, avoiding `noalias`/Stacked Borrows UB across C->Rust re-entrant callbacks).
    state: *mut HostState,
    instruction_limit: i32,
}

// SAFETY: LuaVm is always accessed exclusively under a Mutex; Lua 5.4 states carry no thread-local affinity.
unsafe impl Send for LuaVm {}

impl LuaVm {
    pub fn open(
        host: HostApiV0,
        max_bytes: usize,
        instruction_limit: i32,
    ) -> Result<Self, &'static str> {
        #[cfg(all(target_arch = "aarch64", target_os = "linux", target_env = "gnu"))]
        {
            let state = Box::into_raw(Box::new(HostState::new(host)));
            let callbacks = RudroidLuaHostCallbacks {
                user: state.cast::<c_void>(),
                log_info: Some(cb_log_info),
                log_error: Some(cb_log_error),
                set_target_fps: Some(cb_set_target_fps),
                get_target_fps: Some(cb_get_target_fps),
                register_rule: Some(cb_register_rule),
                register_on_ready: Some(cb_register_on_ready),
                register_on_scene_loaded: Some(cb_register_on_scene_loaded),
                register_hook: Some(cb_register_hook),
            };
            // SAFETY: `state` is heap-allocated via `Box::into_raw` and stays live until `Drop`
            // closes `raw` first and then reclaims `state`.
            let raw = unsafe { rudroid_lua_open(max_bytes, &callbacks) };
            if raw.is_null() {
                // SAFETY: `raw` failed to open; reclaim `state` immediately.
                unsafe { drop(Box::from_raw(state)) };
                return Err("failed to initialize sandboxed Lua 5.4 VM (memory budget too small)");
            }
            Ok(Self {
                raw,
                state,
                instruction_limit,
            })
        }
        #[cfg(not(all(target_arch = "aarch64", target_os = "linux", target_env = "gnu")))]
        {
            let _ = (host, max_bytes, instruction_limit);
            Err("Lua 5.4 native bridge requires Linux ARM64 GNU")
        }
    }

    pub fn state(&self) -> &HostState {
        // SAFETY: `self.state` is live for `self` and no C callback is active while Rust holds `&self`.
        unsafe { &*self.state }
    }

    pub fn close_registration(&mut self) {
        // SAFETY: exclusive `&mut self` with no active C callback.
        unsafe { (*self.state).registration_closed = true };
    }

    #[cfg(test)]
    pub fn state_mut(&mut self) -> &mut HostState {
        // SAFETY: exclusive `&mut self` with no active C callback.
        unsafe { &mut *self.state }
    }

    pub fn used_bytes(&self) -> usize {
        #[cfg(all(target_arch = "aarch64", target_os = "linux", target_env = "gnu"))]
        {
            // SAFETY: `self.raw` is a live VM owned by `self`.
            unsafe { rudroid_lua_used_bytes(self.raw) }
        }
        #[cfg(not(all(target_arch = "aarch64", target_os = "linux", target_env = "gnu")))]
        {
            0
        }
    }

    pub fn run_chunk(&mut self, name: &str, src: &str) -> Result<(), String> {
        #[cfg(all(target_arch = "aarch64", target_os = "linux", target_env = "gnu"))]
        {
            let cname = CString::new(name).unwrap_or_else(|_| CString::new("plugin.lua").unwrap());
            let mut err = [0u8; 512];
            // SAFETY: `self.raw` is live; `src` bytes are valid for `src.len()`; `err` is writable.
            let rc = unsafe {
                rudroid_lua_run_chunk(
                    self.raw,
                    cname.as_ptr(),
                    src.as_ptr().cast::<c_char>(),
                    src.len(),
                    self.instruction_limit,
                    err.as_mut_ptr().cast::<c_char>(),
                    err.len(),
                )
            };
            if rc == 0 {
                Ok(())
            } else {
                let text = CStr::from_bytes_until_nul(&err)
                    .map(|c| c.to_string_lossy().into_owned())
                    .unwrap_or_else(|_| "lua execution failed".to_owned());
                Err(text)
            }
        }
        #[cfg(not(all(target_arch = "aarch64", target_os = "linux", target_env = "gnu")))]
        {
            let _ = (name, src);
            Err("Lua 5.4 native bridge requires Linux ARM64 GNU".to_owned())
        }
    }

    pub fn call_ref(
        &mut self,
        func_ref: i32,
        scene_name: Option<&str>,
        phase: Option<&str>,
    ) -> Result<(), String> {
        #[cfg(all(target_arch = "aarch64", target_os = "linux", target_env = "gnu"))]
        {
            let c_scene = scene_name
                .map(|s| CString::new(s).unwrap_or_else(|_| CString::new("").unwrap()));
            let c_phase =
                phase.map(|s| CString::new(s).unwrap_or_else(|_| CString::new("").unwrap()));
            let mut err = [0u8; 512];
            // SAFETY: `self.raw` is live; optional C strings remain live for the duration of the call.
            let rc = unsafe {
                rudroid_lua_call_ref(
                    self.raw,
                    func_ref,
                    c_scene.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
                    c_phase.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
                    self.instruction_limit,
                    err.as_mut_ptr().cast::<c_char>(),
                    err.len(),
                )
            };
            if rc == 0 {
                Ok(())
            } else {
                let text = CStr::from_bytes_until_nul(&err)
                    .map(|c| c.to_string_lossy().into_owned())
                    .unwrap_or_else(|_| "lua callback failed".to_owned());
                Err(text)
            }
        }
        #[cfg(not(all(target_arch = "aarch64", target_os = "linux", target_env = "gnu")))]
        {
            let _ = (func_ref, scene_name, phase);
            Err("Lua 5.4 native bridge requires Linux ARM64 GNU".to_owned())
        }
    }

    /// True if the script registered any persistent L2 callbacks (`on_scene_loaded` or `unity.hook`).
    /// When false, the caller can immediately drop this VM after installing L1 rules and running `on_ready`.
    pub fn needs_persistent_vm(&self) -> bool {
        let s = self.state();
        !s.on_scene_loaded.is_empty() || !s.hooks.is_empty()
    }
}

impl Drop for LuaVm {
    fn drop(&mut self) {
        #[cfg(all(target_arch = "aarch64", target_os = "linux", target_env = "gnu"))]
        {
            if !self.raw.is_null() {
                // SAFETY: close the Lua VM BEFORE reclaiming `self.state` so no allocator/callback
                // can ever observe a freed HostState.
                unsafe { rudroid_lua_close(self.raw) };
                self.raw = std::ptr::null_mut();
            }
        }
        if !self.state.is_null() {
            // SAFETY: `self.state` came from `Box::into_raw` and `self.raw` is already closed.
            unsafe { drop(Box::from_raw(self.state)) };
            self.state = std::ptr::null_mut();
        }
    }
}
