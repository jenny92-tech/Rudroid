//! INPUT:  active pinned GLES driver, immutable shader policy and caller-owned GL arguments
//! OUTPUT:  source rewrites and context-specific disabled-program draw suppression
//! POS:    native shader boundary; no guest strings or executable pointers outlive their call
#![deny(unsafe_op_in_unsafe_fn)]
use super::{active, Graphics};
use std::{
    cell::Cell,
    ffi::{c_char, c_void, CStr},
    sync::Mutex,
    time::Instant,
};
const MAX_SOURCE: usize = 1024 * 1024;
static EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
static CHANGING: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub(super) struct Change;
pub(super) fn begin_change() -> Change {
    CHANGING.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    EPOCH.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    Change
}
impl Drop for Change {
    fn drop(&mut self) {
        EPOCH.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        CHANGING.fetch_sub(1, std::sync::atomic::Ordering::Release);
    }
}

static SKIPPED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
#[cfg(test)]
pub(super) fn skipped_draws() -> u64 {
    SKIPPED.load(std::sync::atomic::Ordering::Relaxed)
}
static STATE: Mutex<Option<super::super::shader_state::State>> = Mutex::new(None);
thread_local! {static BINDING:Cell<(bool,u64)>=const{Cell::new((false,0))};}
fn with_state<T>(f: impl FnOnce(&mut super::super::shader_state::State) -> T) -> T {
    let mut state = STATE.lock().unwrap();
    f(state.get_or_insert_with(Default::default))
}
macro_rules! native {
    ($g:expr,$name:expr,$ty:ty) => {{
        static FUNCTION: std::sync::OnceLock<$ty> = std::sync::OnceLock::new();
        if let Some(function) = FUNCTION.get() {
            *function
        } else {
            let address = $g.native_address($name);
            if address == 0 {
                return;
            }
            // SAFETY: exact private GLES prototype; driver code is process-pinned and
            // each wrapper requires the caller's current context and native arguments.
            let function = unsafe { std::mem::transmute::<usize, $ty>(address) };
            let _ = FUNCTION.set(function);
            function
        }
    }};
}
pub(super) fn symbol(name: &[u8]) -> usize {
    let policy = super::super::shader_policy::policy();
    let cache = super::super::shader_cache::active();
    if !policy.enabled() && !cache {
        return 0;
    }
    let track_lifecycle = policy.skip || cache;
    match name {
        b"glShaderSource" => shader_source as usize,
        b"glCompileShader" if track_lifecycle => compile_shader as usize,
        b"glDeleteShader" if track_lifecycle => delete_shader as usize,
        b"glShaderBinary" if track_lifecycle => shader_binary as usize,
        b"glBindAttribLocation" if cache => bind_attrib_location as usize,
        b"glTransformFeedbackVaryings" if cache => transform_feedback_varyings as usize,
        b"glLinkProgram" if track_lifecycle => link_program as usize,
        b"glUseProgram" if policy.skip => use_program as usize,
        b"glDeleteProgram" if track_lifecycle => delete_program as usize,
        b"glDrawArrays" if policy.skip => draw_arrays as usize,
        b"glDrawElements" if policy.skip => draw_elements as usize,
        b"glDrawArraysInstanced" if policy.skip => draw_arrays_instanced as usize,
        b"glDrawElementsInstanced" if policy.skip => draw_elements_instanced as usize,
        _ => 0,
    }
}
pub(super) fn add_context(context: usize, share: usize) {
    with_state(|s| s.add_context(context, share));
}
pub(super) fn context_group(context: usize) -> u64 {with_state(|s| s.context_group(context))}
pub(super) fn forget_context(context: usize) {
    if let Some(group)=with_state(|s| s.forget_context(context)) {super::texture_gl::retire(group);}
}
fn current_skip() -> bool {
    let skip = BINDING
        .try_with(|b| {
            let (skip, epoch) = b.get();
            skip && CHANGING.load(std::sync::atomic::Ordering::Acquire) == 0
                && epoch == EPOCH.load(std::sync::atomic::Ordering::Acquire)
        })
        .unwrap_or(false);
    if skip {
        let count = SKIPPED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        // Startup evidence only. Rendering must not periodically format/write
        // stderr merely because an optional optimization keeps succeeding.
        if count <= 3 {
            rudroid_common::diagnostic!("[GLES] disabled shader draws skipped={count}");
        }
    }
    skip
}
/// # Safety
/// Call after a successful native context bind, before forwarding guest drawing.
pub(super) unsafe fn refresh_binding(g: &Graphics, install: Option<u32>) {
    if !super::super::shader_policy::policy().skip {
        return;
    }
    // SAFETY: exact current-context and scalar query ABI on the active pinned driver.
    unsafe {
        let context = (g.driver.current_context)() as usize;
        if context == 0 {
            let _ = BINDING.try_with(|b| b.set((false, EPOCH.load(std::sync::atomic::Ordering::Acquire))));
            return;
        }
        let addr = g.native_address(c"glGetIntegerv");
        if addr == 0 {
            return;
        }
        let q: unsafe extern "C" fn(u32, *mut i32) = std::mem::transmute(addr);
        let mut program = 0;
        q(0x8b8d, &mut program);
        let epoch = EPOCH.load(std::sync::atomic::Ordering::Acquire);
        let skip =
            with_state(|s| s.binding(context, program as u32, install == Some(program as u32)));
        let _ = BINDING.try_with(|b| b.set((skip, epoch)));
    }
}
/// # Safety
/// Matches glShaderSource: count valid string pointers, optional count lengths; all
/// readable spans/NUL-terminated strings and the current context are caller-owned.
unsafe extern "C" fn shader_source(
    shader: u32,
    count: i32,
    strings: *const *const c_char,
    lengths: *const i32,
) {
    let Some(g) = active() else {
        return;
    };
    let call = native!(
        g,
        c"glShaderSource",
        unsafe extern "C" fn(u32, i32, *const *const c_char, *const i32)
    );
    // SAFETY: caller's GL pointer contract. Bounds cap allocations; native glShaderSource
    // copies the owned replacement synchronously before its backing Vec is dropped.
    unsafe {
        let context = (g.driver.current_context)() as usize;
        with_state(|s| s.source(context, shader, false));
        if !(1..=1024).contains(&count) || strings.is_null() {
            call(shader, count, strings, lengths);
            return;
        }
        let mut source = Vec::new();
        for i in 0..count as usize {
            let text = *strings.add(i);
            if text.is_null() {
                continue;
            }
            let size = if lengths.is_null() {
                -1
            } else {
                *lengths.add(i)
            };
            let bytes = if size < 0 {
                CStr::from_ptr(text).to_bytes()
            } else {
                std::slice::from_raw_parts(text.cast::<u8>(), size as usize)
            };
            if source
                .len()
                .checked_add(bytes.len())
                .is_none_or(|len| len > MAX_SOURCE)
            {
                call(shader, count, strings, lengths);
                return;
            }
            source.extend_from_slice(bytes);
        }
        let Ok(source) = std::str::from_utf8(&source) else {
            call(shader, count, strings, lengths);
            return;
        };
        let address = g.native_address(c"glGetShaderiv");
        if address == 0 {
            call(shader, count, strings, lengths);
            return;
        }
        let q: unsafe extern "C" fn(u32, u32, *mut i32) = std::mem::transmute(address);
        let mut kind = 0;
        q(shader, 0x8b4f, &mut kind);
        if let Some(rewritten) = super::super::shader_policy::policy().rewrite(kind as u32, source)
        {
            let len = rewritten.source.len() as i32;
            let text = rewritten.source.as_ptr().cast::<c_char>();
            call(shader, 1, &text, &len);
            let context = (g.driver.current_context)() as usize;
            let stage = super::super::shader_cache::active().then_some((kind as u32, rewritten.source));
            with_state(|s| s.source_with_stage(context, shader, rewritten.skip, stage));
        } else {
            call(shader, count, strings, lengths);
            let context = (g.driver.current_context)() as usize;
            let stage = super::super::shader_cache::active().then(|| (kind as u32, source.to_owned()));
            with_state(|s| s.source_with_stage(context, shader, false, stage));
        }
    }
}
/// # Safety
/// Exact native bind-attrib ABI; `name` is a caller-owned NUL-terminated string.
unsafe extern "C" fn bind_attrib_location(program: u32, index: u32, name: *const c_char) {
    let Some(g) = active() else {
        return;
    };
    let call = native!(
        g,
        c"glBindAttribLocation",
        unsafe extern "C" fn(u32, u32, *const c_char)
    );
    // SAFETY: Forward the guest arguments under this entry point's native GLES contract.
    unsafe { call(program, index, name) };
    if !name.is_null() {
        // SAFETY: caller passed a valid NUL-terminated attribute name and active context.
        unsafe {
            let context = (g.driver.current_context)() as usize;
            match CStr::from_ptr(name).to_str() {
                Ok(text) => with_state(|s| s.bind_attrib_location(context, program, index, text.to_owned())),
                Err(_) => with_state(|s| s.mark_program_uncacheable(context, program)),
            }
        }
    }
}
/// # Safety
/// Exact native transform-feedback varyings ABI on the caller's current context.
unsafe extern "C" fn transform_feedback_varyings(
    program: u32,
    count: i32,
    varyings: *const *const c_char,
    buffer_mode: u32,
) {
    let Some(g) = active() else {
        return;
    };
    let call = native!(
        g,
        c"glTransformFeedbackVaryings",
        unsafe extern "C" fn(u32, i32, *const *const c_char, u32)
    );
    // SAFETY: Forward the guest arguments under this entry point's native GLES contract.
    unsafe { call(program, count, varyings, buffer_mode) };
    // SAFETY: current-context query is valid on the pinned driver.
    unsafe {
        let context = (g.driver.current_context)() as usize;
        with_state(|s| s.mark_program_uncacheable(context, program));
    }
}
/// # Safety
/// Current context is valid and `program` is a linked native GLES program object.
unsafe fn try_load_cached_binary(
    g: &Graphics,
    program: u32,
    blob: &super::super::shader_cache::CachedBinary,
) -> Option<u64> {
    let mut addr = g.native_address(c"glProgramBinary");
    if addr == 0 {
        addr = g.native_address(c"glProgramBinaryOES");
    }
    let query_addr = g.native_address(c"glGetProgramiv");
    if addr == 0 || query_addr == 0 {
        return None;
    }
    let start = Instant::now();
    // SAFETY: exact GLES glProgramBinary/glGetProgramiv ABI; blob bytes live for the call.
    unsafe {
        let load: unsafe extern "C" fn(u32, u32, *const c_void, i32) = std::mem::transmute(addr);
        let query: unsafe extern "C" fn(u32, u32, *mut i32) = std::mem::transmute(query_addr);
        load(program, blob.format, blob.bytes.as_ptr().cast(), blob.bytes.len() as i32);
        let mut linked = 0;
        query(program, 0x8b82, &mut linked);
        if linked != 0 {
            return Some(start.elapsed().as_nanos() as u64);
        }
        // Drain any GL error raised by a rejected cached binary before falling back to glLinkProgram.
        let err_addr = g.native_address(c"glGetError");
        if err_addr != 0 {
            let get_err: unsafe extern "C" fn() -> u32 = std::mem::transmute(err_addr);
            for _ in 0..8 {
                if get_err() == 0 {
                    break;
                }
            }
        }
    }
    None
}
/// # Safety
/// Current context is valid and `program` just linked successfully.
unsafe fn fetch_program_binary(g: &Graphics, program: u32) -> Option<(u32, Vec<u8>)> {
    let query_addr = g.native_address(c"glGetProgramiv");
    let mut get_addr = g.native_address(c"glGetProgramBinary");
    if get_addr == 0 {
        get_addr = g.native_address(c"glGetProgramBinaryOES");
    }
    if query_addr == 0 || get_addr == 0 {
        return None;
    }
    // SAFETY: exact GLES glGetProgramiv / glGetProgramBinary ABI with bounded output buffer.
    unsafe {
        let query: unsafe extern "C" fn(u32, u32, *mut i32) = std::mem::transmute(query_addr);
        let get_bin: unsafe extern "C" fn(u32, i32, *mut i32, *mut u32, *mut c_void) =
            std::mem::transmute(get_addr);
        let mut byte_len = 0i32;
        query(program, 0x8741, &mut byte_len);
        if byte_len <= 0 || (byte_len as usize) > super::super::shader_cache::MAX_BINARY_BYTES {
            return None;
        }
        let mut buf = vec![0u8; byte_len as usize];
        let mut written = 0i32;
        let mut format = 0u32;
        get_bin(
            program,
            byte_len,
            &mut written,
            &mut format,
            buf.as_mut_ptr().cast(),
        );
        if written <= 0 || written > byte_len {
            return None;
        }
        buf.truncate(written as usize);
        Some((format, buf))
    }
}
/// # Safety
/// Exact native program APIs on the caller's current context.
unsafe extern "C" fn link_program(program: u32) {
    let Some(g) = active() else {
        return;
    };
    let call = native!(g, c"glLinkProgram", unsafe extern "C" fn(u32));
    let q = native!(g, c"glGetProgramiv", unsafe extern "C" fn(u32, u32, *mut i32));
    let attached = native!(
        g,
        c"glGetAttachedShaders",
        unsafe extern "C" fn(u32, i32, *mut i32, *mut u32)
    );
    let cache_active = super::super::shader_cache::active();
    let mut pre_shaders = [0u32; 32];
    let mut pre_written = 0i32;
    let mut pre_program: Option<(
        super::super::shader_cache::ProgramSource,
        super::super::shader_cache::ProgramKey,
    )> = None;
    if cache_active {
        // SAFETY: current context and bounded attached-shader query before link.
        unsafe {
            attached(program, 32, &mut pre_written, pre_shaders.as_mut_ptr());
            let count = pre_written.clamp(0, 32) as usize;
            let context = (g.driver.current_context)() as usize;
            if let Some(src) =
                with_state(|s| s.program_source(context, program, &pre_shaders[..count]))
            {
                let key = src.key();
                if let Some(blob) = super::super::shader_cache::lookup(&key) {
                    let changing = begin_change();
                    if let Some(hit_ns) = try_load_cached_binary(&g, program, &blob) {
                        super::super::shader_cache::record_hit(hit_ns);
                        with_state(|s| s.linked(context, program, &pre_shaders[..count]));
                        drop(changing);
                        refresh_binding(&g, Some(program));
                        return;
                    }
                    drop(changing);
                    super::super::shader_cache::record_reject(&key);
                }
                pre_program = Some((src, key));
            }
        }
        if pre_program.is_some() && super::super::shader_cache::should_retrieve_binary() {
            let param_addr = g.native_address(c"glProgramParameteri");
            if param_addr != 0 {
                // SAFETY: GL_PROGRAM_BINARY_RETRIEVABLE_HINT (0x8257) = GL_TRUE (1).
                unsafe {
                    let set_param: unsafe extern "C" fn(u32, u32, i32) =
                        std::mem::transmute(param_addr);
                    set_param(program, 0x8257, 1);
                }
            }
        }
    }
    let changing = begin_change();
    let start = cache_active.then(Instant::now);
    // SAFETY: Forward the guest arguments under this entry point’s native GLES contract.
    unsafe { call(program) };
    let link_ns = start.map_or(0, |t| t.elapsed().as_nanos() as u64);
    let mut linked = 0;
    // SAFETY: The query writes to the local output of the declared GLES type.
    unsafe { q(program, 0x8b82, &mut linked) };
    if linked != 0 {
        let mut shaders = [0u32; 32];
        let mut written = 0;
        // SAFETY: The query writes to the local output of the declared GLES type.
        unsafe { attached(program, 32, &mut written, shaders.as_mut_ptr()) };
        // SAFETY: successful link/current context; native output is bounded by the array capacity.
        unsafe {
            let context = (g.driver.current_context)() as usize;
            with_state(|s| s.linked(context, program, &shaders[..written.clamp(0, 32) as usize]));
            drop(changing);
            refresh_binding(&g, Some(program));
            if cache_active {
                if let Some((src, key)) = pre_program {
                    let fetched = if super::super::shader_cache::should_retrieve_binary() {
                        fetch_program_binary(&g, program)
                    } else {
                        None
                    };
                    super::super::shader_cache::record_miss(
                        &src,
                        &key,
                        link_ns,
                        fetched.as_ref().map(|(fmt, bytes)| (*fmt, bytes.as_slice())),
                    );
                } else {
                    super::super::shader_cache::record_uncacheable_link(link_ns);
                }
            }
        }
    }
}
/// # Safety
/// Exact native use-program API on the caller's current context; the actual bound
/// program is queried so a rejected invalid program never changes cached draw behavior.
unsafe extern "C" fn use_program(program: u32) {
    let Some(g) = active() else {
        return;
    };
    let call = native!(g, c"glUseProgram", unsafe extern "C" fn(u32));
    // SAFETY: Forward the guest arguments under this entry point’s native GLES contract.
    unsafe { call(program) }; // SAFETY: native binding completed, current context remains owned by this thread.
    unsafe {
        refresh_binding(&g, Some(program));
    }
}
/// # Safety
/// Native deletion may be deferred while bound. Keep the current executable's flag;
/// only discard name-cache entries, and refresh on the next bind/context switch.
unsafe extern "C" fn delete_program(program: u32) {
    let Some(g) = active() else {
        return;
    };
    let call = native!(g, c"glDeleteProgram", unsafe extern "C" fn(u32));
    // SAFETY: Forward the guest arguments under this entry point’s native GLES contract.
    unsafe { call(program) };
    // SAFETY: current-context query is valid; native deletion completed before metadata retirement.
    unsafe {
        with_state(|s| s.delete_program((g.driver.current_context)() as usize, program));
    }
}
/// # Safety
/// All draw arguments/client pointers obey the corresponding native GLES contract.
unsafe extern "C" fn draw_arrays(mode: u32, first: i32, count: i32) {
    if current_skip() {
        return;
    }
    let Some(g) = active() else {
        return;
    };
    let call = native!(g, c"glDrawArrays", unsafe extern "C" fn(u32, i32, i32));
    // SAFETY: Forward the guest arguments under this entry point’s native GLES contract.
    unsafe { call(mode, first, count) };
}
/// # Safety
/// Native element buffer/client indices remain readable for the native draw.
unsafe extern "C" fn draw_elements(mode: u32, count: i32, kind: u32, indices: *const c_void) {
    if current_skip() {
        return;
    }
    let Some(g) = active() else {
        return;
    };
    let call = native!(
        g,
        c"glDrawElements",
        unsafe extern "C" fn(u32, i32, u32, *const c_void)
    );
    // SAFETY: Forward the guest arguments under this entry point’s native GLES contract.
    unsafe { call(mode, count, kind, indices) };
}
/// # Safety
/// Exact native instanced array-draw contract and current context.
unsafe extern "C" fn draw_arrays_instanced(mode: u32, first: i32, count: i32, instances: i32) {
    if current_skip() {
        return;
    }
    let Some(g) = active() else {
        return;
    };
    let call = native!(
        g,
        c"glDrawArraysInstanced",
        unsafe extern "C" fn(u32, i32, i32, i32)
    );
    // SAFETY: Forward the guest arguments under this entry point’s native GLES contract.
    unsafe { call(mode, first, count, instances) };
}
/// # Safety
/// Exact native instanced element-draw contract and current context.
unsafe extern "C" fn draw_elements_instanced(
    mode: u32,
    count: i32,
    kind: u32,
    indices: *const c_void,
    instances: i32,
) {
    if current_skip() {
        return;
    }
    let Some(g) = active() else {
        return;
    };
    let call = native!(
        g,
        c"glDrawElementsInstanced",
        unsafe extern "C" fn(u32, i32, u32, *const c_void, i32)
    );
    // SAFETY: Forward the guest arguments under this entry point’s native GLES contract.
    unsafe { call(mode, count, kind, indices, instances) };
}

/// # Safety
/// Exact native compile API and current context; only success publishes executable metadata.
unsafe extern "C" fn compile_shader(shader: u32) {
    let Some(g) = active() else {
        return;
    };
    let call = native!(g, c"glCompileShader", unsafe extern "C" fn(u32));
    let track_time = super::super::shader_cache::active();
    let start = track_time.then(Instant::now);
    // SAFETY: Forward the guest arguments under this entry point’s native GLES contract.
    unsafe { call(shader) };
    if let Some(start) = start {
        super::super::shader_cache::record_compile_ns(start.elapsed().as_nanos() as u64);
    }
    let q = native!(g, c"glGetShaderiv", unsafe extern "C" fn(u32, u32, *mut i32));
    let mut compiled = 0;
    // SAFETY: The query writes to the local output of the declared GLES type.
    unsafe { q(shader, 0x8b81, &mut compiled) };
    if compiled != 0 {
        // SAFETY: current native context remains live across synchronous compile.
        unsafe {
            with_state(|s| s.compiled((g.driver.current_context)() as usize, shader));
        }
    }
}
/// # Safety
/// Native delete may defer reclamation while attached; retain its compiled marker until gone.
unsafe extern "C" fn delete_shader(shader: u32) {
    let Some(g) = active() else {
        return;
    };
    let call = native!(g, c"glDeleteShader", unsafe extern "C" fn(u32));
    // SAFETY: Forward the guest arguments under this entry point’s native GLES contract.
    unsafe { call(shader) };
    let exists = native!(g, c"glIsShader", unsafe extern "C" fn(u32) -> u8);
    // SAFETY: The session pins this driver entry and the caller owns the current context.
    if unsafe { exists(shader) } == 0 {
        // SAFETY: current context; driver confirms the shader name has been reclaimed.
        unsafe {
            with_state(|s| s.forget_shader((g.driver.current_context)() as usize, shader));
        }
    }
}
/// # Safety
/// Exact native binary arguments: count readable names and length readable binary bytes.
unsafe extern "C" fn shader_binary(
    count: i32,
    shaders: *const u32,
    format: u32,
    binary: *const c_void,
    length: i32,
) {
    let Some(g) = active() else {
        return;
    };
    let call = native!(
        g,
        c"glShaderBinary",
        unsafe extern "C" fn(i32, *const u32, u32, *const c_void, i32)
    );
    // SAFETY: Forward the guest arguments under this entry point’s native GLES contract.
    unsafe { call(count, shaders, format, binary, length) };
    // SAFETY: caller's readable name array; bounded bookkeeping never reads beyond count.
    unsafe {
        if (1..=4096).contains(&count) && !shaders.is_null() {
            let context = (g.driver.current_context)() as usize;
            with_state(|s| {
                for id in std::slice::from_raw_parts(shaders, count as usize) {
                    s.shader_binary(context, *id);
                }
            });
        }
    }
}
/// # Safety
/// Call only after native ProgramBinary; successful binary loads are never source-derived skips.
pub(super) unsafe fn program_binary_loaded(g: &Graphics, program: u32) {
    let q = native!(g, c"glGetProgramiv", unsafe extern "C" fn(u32, u32, *mut i32));
    let mut linked = 0;
    // SAFETY: The query writes to the local output of the declared GLES type.
    unsafe { q(program, 0x8b82, &mut linked) };
    if linked != 0 {
        // SAFETY: current context and successful native binary operation.
        unsafe {
            with_state(|s| s.set_program((g.driver.current_context)() as usize, program, false));
            EPOCH.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            refresh_binding(g, Some(program));
        }
    }
}
