//! INPUT:  live SDL GLES context, cache directory, cross-platform GLSL corpus and shader_policy bits
//! OUTPUT:  stamp check or streaming per-program binary precompilation with live brand progress bar
//! POS:    native GLES precompile driver; renders directly on the single owned SDL window (KMSDRM & Wayland safe)
#![deny(unsafe_op_in_unsafe_fn)]

use super::shader_cache::{
    Corpus, DiskStore, DriverFingerprint, ProgramSource, StampStatus, MAX_BINARY_BYTES,
};
use super::shader_policy::Policy;
use super::startup_brand;
use super::window::SdlSession;
use rudroid_common::sdl_abi::{
    CRudroidShaderCacheReport, SHADER_CACHE_STATUS_NEEDS_PRECOMPILE, SHADER_CACHE_STATUS_OK,
    SHADER_CACHE_STATUS_UNSUPPORTED,
};
use std::ffi::{c_char, c_void, CStr, CString};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

struct GlProcs {
    get_string: unsafe extern "C" fn(u32) -> *const u8,
    get_integerv: unsafe extern "C" fn(u32, *mut i32),
    create_shader: unsafe extern "C" fn(u32) -> u32,
    shader_source: unsafe extern "C" fn(u32, i32, *const *const c_char, *const i32),
    compile_shader: unsafe extern "C" fn(u32),
    get_shaderiv: unsafe extern "C" fn(u32, u32, *mut i32),
    delete_shader: unsafe extern "C" fn(u32),
    create_program: unsafe extern "C" fn() -> u32,
    attach_shader: unsafe extern "C" fn(u32, u32),
    bind_attrib_location: unsafe extern "C" fn(u32, u32, *const c_char),
    program_parameteri: Option<unsafe extern "C" fn(u32, u32, i32)>,
    link_program: unsafe extern "C" fn(u32),
    get_programiv: unsafe extern "C" fn(u32, u32, *mut i32),
    get_program_binary: Option<unsafe extern "C" fn(u32, i32, *mut i32, *mut u32, *mut c_void)>,
    delete_program: unsafe extern "C" fn(u32),
}

struct DrawProcs {
    viewport: unsafe extern "C" fn(i32, i32, i32, i32),
    clear_color: unsafe extern "C" fn(f32, f32, f32, f32),
    clear: unsafe extern "C" fn(u32),
    active_texture: unsafe extern "C" fn(u32),
    gen_textures: unsafe extern "C" fn(i32, *mut u32),
    bind_texture: unsafe extern "C" fn(u32, u32),
    tex_parameteri: unsafe extern "C" fn(u32, u32, i32),
    tex_image_2d: unsafe extern "C" fn(u32, i32, i32, i32, i32, i32, u32, u32, *const c_void),
    delete_textures: unsafe extern "C" fn(i32, *const u32),
    gen_buffers: unsafe extern "C" fn(i32, *mut u32),
    bind_buffer: unsafe extern "C" fn(u32, u32),
    buffer_data: unsafe extern "C" fn(u32, isize, *const c_void, u32),
    delete_buffers: unsafe extern "C" fn(i32, *const u32),
    get_attrib_location: unsafe extern "C" fn(u32, *const c_char) -> i32,
    vertex_attrib_pointer: unsafe extern "C" fn(u32, i32, u32, u8, i32, *const c_void),
    enable_vertex_attrib_array: unsafe extern "C" fn(u32),
    disable_vertex_attrib_array: unsafe extern "C" fn(u32),
    use_program: unsafe extern "C" fn(u32),
    draw_arrays: unsafe extern "C" fn(u32, i32, i32),
}

fn proc_addr(name: &CStr) -> usize {
    // SAFETY: `name` is NUL-terminated and an SDL GLES context is live on this thread.
    unsafe { sdl2::sys::SDL_GL_GetProcAddress(name.as_ptr()) as usize }
}

unsafe fn load_gl_procs() -> Result<GlProcs, String> {
    macro_rules! req {
        ($name:expr, $ty:ty) => {{
            let addr = proc_addr($name);
            if addr == 0 {
                return Err(format!("missing native GLES entry {:?}", $name));
            }
            // SAFETY: exact GLES prototype on an active pinned driver context.
            unsafe { std::mem::transmute::<usize, $ty>(addr) }
        }};
    }
    let param_addr = proc_addr(c"glProgramParameteri");
    let program_parameteri = if param_addr != 0 {
        // SAFETY: exact GLES 3.0 glProgramParameteri prototype.
        Some(unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(u32, u32, i32)>(param_addr) })
    } else {
        None
    };
    let mut bin_addr = proc_addr(c"glGetProgramBinary");
    if bin_addr == 0 {
        bin_addr = proc_addr(c"glGetProgramBinaryOES");
    }
    let get_program_binary = if bin_addr != 0 {
        // SAFETY: exact GLES glGetProgramBinary(OES) prototype.
        Some(unsafe {
            std::mem::transmute::<
                usize,
                unsafe extern "C" fn(u32, i32, *mut i32, *mut u32, *mut c_void),
            >(bin_addr)
        })
    } else {
        None
    };
    Ok(GlProcs {
        get_string: req!(c"glGetString", unsafe extern "C" fn(u32) -> *const u8),
        get_integerv: req!(c"glGetIntegerv", unsafe extern "C" fn(u32, *mut i32)),
        create_shader: req!(c"glCreateShader", unsafe extern "C" fn(u32) -> u32),
        shader_source: req!(
            c"glShaderSource",
            unsafe extern "C" fn(u32, i32, *const *const c_char, *const i32)
        ),
        compile_shader: req!(c"glCompileShader", unsafe extern "C" fn(u32)),
        get_shaderiv: req!(c"glGetShaderiv", unsafe extern "C" fn(u32, u32, *mut i32)),
        delete_shader: req!(c"glDeleteShader", unsafe extern "C" fn(u32)),
        create_program: req!(c"glCreateProgram", unsafe extern "C" fn() -> u32),
        attach_shader: req!(c"glAttachShader", unsafe extern "C" fn(u32, u32)),
        bind_attrib_location: req!(
            c"glBindAttribLocation",
            unsafe extern "C" fn(u32, u32, *const c_char)
        ),
        program_parameteri,
        link_program: req!(c"glLinkProgram", unsafe extern "C" fn(u32)),
        get_programiv: req!(c"glGetProgramiv", unsafe extern "C" fn(u32, u32, *mut i32)),
        get_program_binary,
        delete_program: req!(c"glDeleteProgram", unsafe extern "C" fn(u32)),
    })
}

unsafe fn load_draw_procs() -> Option<DrawProcs> {
    macro_rules! opt {
        ($name:expr, $ty:ty) => {{
            let addr = proc_addr($name);
            if addr == 0 {
                return None;
            }
            // SAFETY: exact GLES 2.0/3.0 prototype on active context.
            unsafe { std::mem::transmute::<usize, $ty>(addr) }
        }};
    }
    Some(DrawProcs {
        viewport: opt!(c"glViewport", unsafe extern "C" fn(i32, i32, i32, i32)),
        clear_color: opt!(c"glClearColor", unsafe extern "C" fn(f32, f32, f32, f32)),
        clear: opt!(c"glClear", unsafe extern "C" fn(u32)),
        active_texture: opt!(c"glActiveTexture", unsafe extern "C" fn(u32)),
        gen_textures: opt!(c"glGenTextures", unsafe extern "C" fn(i32, *mut u32)),
        bind_texture: opt!(c"glBindTexture", unsafe extern "C" fn(u32, u32)),
        tex_parameteri: opt!(c"glTexParameteri", unsafe extern "C" fn(u32, u32, i32)),
        tex_image_2d: opt!(
            c"glTexImage2D",
            unsafe extern "C" fn(u32, i32, i32, i32, i32, i32, u32, u32, *const c_void)
        ),
        delete_textures: opt!(c"glDeleteTextures", unsafe extern "C" fn(i32, *const u32)),
        gen_buffers: opt!(c"glGenBuffers", unsafe extern "C" fn(i32, *mut u32)),
        bind_buffer: opt!(c"glBindBuffer", unsafe extern "C" fn(u32, u32)),
        buffer_data: opt!(
            c"glBufferData",
            unsafe extern "C" fn(u32, isize, *const c_void, u32)
        ),
        delete_buffers: opt!(c"glDeleteBuffers", unsafe extern "C" fn(i32, *const u32)),
        get_attrib_location: opt!(
            c"glGetAttribLocation",
            unsafe extern "C" fn(u32, *const c_char) -> i32
        ),
        vertex_attrib_pointer: opt!(
            c"glVertexAttribPointer",
            unsafe extern "C" fn(u32, i32, u32, u8, i32, *const c_void)
        ),
        enable_vertex_attrib_array: opt!(
            c"glEnableVertexAttribArray",
            unsafe extern "C" fn(u32)
        ),
        disable_vertex_attrib_array: opt!(
            c"glDisableVertexAttribArray",
            unsafe extern "C" fn(u32)
        ),
        use_program: opt!(c"glUseProgram", unsafe extern "C" fn(u32)),
        draw_arrays: opt!(c"glDrawArrays", unsafe extern "C" fn(u32, i32, i32)),
    })
}

/// Self-cleaning live GLES progress renderer using the shared Jenny Loong startup_brand layout.
struct ProgressOverlay<'a> {
    gl: &'a GlProcs,
    draw: DrawProcs,
    program: u32,
    vertex: u32,
    fragment: u32,
    texture: u32,
    buffer: u32,
    attrib: u32,
    started: Instant,
    last_draw: Option<Instant>,
}

impl<'a> ProgressOverlay<'a> {
    unsafe fn create(gl: &'a GlProcs, granted: (u8, u8)) -> Option<Self> {
        let draw = unsafe { load_draw_procs()? };
        let directive = if granted.0 >= 3 {
            "#version 300 es"
        } else {
            "#version 100"
        };
        let (input, vout, fin, output, decl, sample) = if granted.0 >= 3 {
            ("in", "out", "in", "fragColor", "out vec4 fragColor;", "texture")
        } else {
            ("attribute", "varying", "varying", "gl_FragColor", "", "texture2D")
        };
        let bg = startup_brand::BACKGROUND;
        let vs_src = format!(
            "{directive}\n{input} vec4 a_pos;\n{vout} mediump vec2 v_uv;\n\
             void main() {{ gl_Position = vec4(a_pos.xy, 0.0, 1.0); v_uv = a_pos.zw; }}\n"
        );
        let fs_src = format!(
            "{directive}\nprecision mediump float;\n\
             {fin} mediump vec2 v_uv;\nuniform sampler2D u_mascot;\n{decl}\n\
             void main() {{\n\
               vec4 bg = vec4({:?}, {:?}, {:?}, {:?});\n\
               if (v_uv.x < -5.5) {{ {output} = vec4(0.80, 0.73, 1.00, 1.0); }}\n\
               else if (v_uv.x < -4.5) {{ {output} = vec4(0.58, 0.45, 0.95, 1.0); }}\n\
               else if (v_uv.x < -3.5) {{ {output} = vec4(0.14, 0.16, 0.22, 1.0); }}\n\
               else if (v_uv.x < -2.5) {{ {output} = vec4(0.64, 0.68, 0.78, 1.0); }}\n\
               else if (v_uv.x < -1.5) {{ {output} = vec4(0.92, 0.90, 0.98, 1.0); }}\n\
               else if (v_uv.x < -0.5) {{ {output} = bg; }}\n\
               else {{ vec4 cat = {sample}(u_mascot, v_uv); {output} = vec4(mix(bg.rgb, cat.rgb, cat.a), 1.0); }}\n\
             }}\n",
            bg[0], bg[1], bg[2], bg[3]
        );
        // SAFETY: active GLES context; every object is tracked in `overlay` for Drop cleanup.
        unsafe {
            let mut overlay = Self {
                gl,
                draw,
                program: (gl.create_program)(),
                vertex: (gl.create_shader)(0x8b31),
                fragment: (gl.create_shader)(0x8b30),
                texture: 0,
                buffer: 0,
                attrib: 0,
                started: Instant::now(),
                last_draw: None,
            };
            if overlay.program == 0 || overlay.vertex == 0 || overlay.fragment == 0 {
                return None;
            }
            for (shader, src) in [(overlay.vertex, &vs_src), (overlay.fragment, &fs_src)] {
                let p = src.as_ptr().cast::<c_char>();
                let len = src.len() as i32;
                (gl.shader_source)(shader, 1, &p, &len);
                (gl.compile_shader)(shader);
                let mut ok = 0;
                (gl.get_shaderiv)(shader, 0x8b81, &mut ok);
                if ok == 0 {
                    return None;
                }
                (gl.attach_shader)(overlay.program, shader);
            }
            (gl.link_program)(overlay.program);
            let mut linked = 0;
            (gl.get_programiv)(overlay.program, 0x8b82, &mut linked);
            if linked == 0 {
                return None;
            }
            let loc = (overlay.draw.get_attrib_location)(overlay.program, c"a_pos".as_ptr());
            if loc < 0 {
                return None;
            }
            overlay.attrib = loc as u32;

            (overlay.draw.active_texture)(0x84c0);
            (overlay.draw.gen_textures)(1, &mut overlay.texture);
            if overlay.texture == 0 {
                return None;
            }
            (overlay.draw.bind_texture)(0x0de1, overlay.texture);
            (overlay.draw.tex_parameteri)(0x0de1, 0x2801, 0x2601);
            (overlay.draw.tex_parameteri)(0x0de1, 0x2800, 0x2601);
            (overlay.draw.tex_parameteri)(0x0de1, 0x2802, 0x812f);
            (overlay.draw.tex_parameteri)(0x0de1, 0x2803, 0x812f);
            (overlay.draw.tex_image_2d)(
                0x0de1,
                0,
                0x1908,
                startup_brand::MASCOT_SIDE,
                startup_brand::MASCOT_SIDE,
                0,
                0x1908,
                0x1401,
                startup_brand::MASCOT.as_ptr().cast(),
            );
            (overlay.draw.gen_buffers)(1, &mut overlay.buffer);
            if overlay.buffer == 0 {
                return None;
            }
            Some(overlay)
        }
    }

    unsafe fn present(&mut self, session: &SdlSession, done: usize, total: usize, force: bool) {
        let now = Instant::now();
        if !force
            && self
                .last_draw
                .is_some_and(|prev| now.duration_since(prev) < Duration::from_millis(33))
        {
            return;
        }
        self.last_draw = Some(now);
        let phase = now.duration_since(self.started).as_secs_f32() * 0.9;
        let (w, h) = session.drawable_size();
        let vertices = startup_brand::progress_vertices(w, h, done, total, phase);
        let bg = startup_brand::BACKGROUND;
        // SAFETY: active GLES context owned by `session`; vertex slice lives across buffer_data.
        unsafe {
            (self.draw.viewport)(0, 0, w as i32, h as i32);
            (self.draw.clear_color)(bg[0], bg[1], bg[2], bg[3]);
            (self.draw.clear)(0x4000);
            (self.draw.active_texture)(0x84c0);
            (self.draw.bind_texture)(0x0de1, self.texture);
            (self.draw.bind_buffer)(0x8892, self.buffer);
            (self.draw.buffer_data)(
                0x8892,
                std::mem::size_of_val(vertices.as_slice()) as isize,
                vertices.as_ptr().cast(),
                0x88e8, // GL_DYNAMIC_DRAW
            );
            (self.draw.use_program)(self.program);
            (self.draw.vertex_attrib_pointer)(self.attrib, 4, 0x1406, 0, 0, std::ptr::null());
            (self.draw.enable_vertex_attrib_array)(self.attrib);
            (self.draw.draw_arrays)(0x0004, 0, vertices.len() as i32);
            (self.draw.disable_vertex_attrib_array)(self.attrib);
            (self.draw.use_program)(0);
            (self.draw.bind_buffer)(0x8892, 0);
        }
        session.swap_window();
    }
}

impl Drop for ProgressOverlay<'_> {
    fn drop(&mut self) {
        // SAFETY: dropped while `SdlSession` and its GLES context are still current.
        unsafe {
            (self.draw.use_program)(0);
            (self.draw.bind_buffer)(0x8892, 0);
            (self.draw.bind_texture)(0x0de1, 0);
            if self.buffer != 0 {
                (self.draw.delete_buffers)(1, &self.buffer);
            }
            if self.texture != 0 {
                (self.draw.delete_textures)(1, &self.texture);
            }
            if self.program != 0 {
                (self.gl.delete_program)(self.program);
            }
            if self.vertex != 0 {
                (self.gl.delete_shader)(self.vertex);
            }
            if self.fragment != 0 {
                (self.gl.delete_shader)(self.fragment);
            }
        }
    }
}

unsafe fn query_fingerprint(gl: &GlProcs, policy: Policy) -> DriverFingerprint {
    let mut vendor = String::new();
    let mut renderer = String::new();
    let mut version = String::new();
    let mut glsl = String::new();
    let mut formats = Vec::new();
    // SAFETY: active GLES context owned by this thread.
    unsafe {
        for (name, slot) in [
            (0x1f00u32, &mut vendor),
            (0x1f01u32, &mut renderer),
            (0x1f02u32, &mut version),
            (0x8b8cu32, &mut glsl),
        ] {
            let p = (gl.get_string)(name);
            if !p.is_null() {
                *slot = CStr::from_ptr(p.cast()).to_string_lossy().into_owned();
            }
        }
        let mut count = 0i32;
        (gl.get_integerv)(0x87fe, &mut count);
        if (1..=64).contains(&count) {
            let mut raw = vec![0i32; count as usize];
            (gl.get_integerv)(0x87ff, raw.as_mut_ptr());
            formats = raw.into_iter().map(|v| v as u32).collect();
        }
    }
    DriverFingerprint::new(vendor, renderer, version, glsl, formats, policy)
}

/// Compile one corpus entry, extract its program binary and immediately delete
/// every shader and program object so GPU/CPU residency stays bounded on 1 GiB devices.
unsafe fn compile_entry(gl: &GlProcs, entry: &ProgramSource) -> Option<(u32, Vec<u8>)> {
    let get_binary = gl.get_program_binary?;
    // SAFETY: active GLES context; every created object is deleted before return.
    unsafe {
        let mut shaders = Vec::with_capacity(entry.stages.len());
        let mut ok = true;
        for stage in &entry.stages {
            let shader = (gl.create_shader)(stage.kind);
            if shader == 0 {
                ok = false;
                break;
            }
            shaders.push(shader);
            let ptr = stage.source.as_ptr().cast::<c_char>();
            let len = stage.source.len() as i32;
            (gl.shader_source)(shader, 1, &ptr, &len);
            (gl.compile_shader)(shader);
            let mut compiled = 0i32;
            (gl.get_shaderiv)(shader, 0x8b81, &mut compiled);
            if compiled == 0 {
                ok = false;
                break;
            }
        }
        let mut result = None;
        if ok {
            let program = (gl.create_program)();
            if program != 0 {
                for &shader in &shaders {
                    (gl.attach_shader)(program, shader);
                }
                for binding in &entry.bindings {
                    if let Ok(cname) = CString::new(binding.name.as_str()) {
                        (gl.bind_attrib_location)(program, binding.index, cname.as_ptr());
                    }
                }
                if let Some(set_param) = gl.program_parameteri {
                    set_param(program, 0x8257, 1);
                }
                (gl.link_program)(program);
                let mut linked = 0i32;
                (gl.get_programiv)(program, 0x8b82, &mut linked);
                if linked != 0 {
                    let mut byte_len = 0i32;
                    (gl.get_programiv)(program, 0x8741, &mut byte_len);
                    if byte_len > 0 && (byte_len as usize) <= MAX_BINARY_BYTES {
                        let mut buf = vec![0u8; byte_len as usize];
                        let mut written = 0i32;
                        let mut format = 0u32;
                        get_binary(
                            program,
                            byte_len,
                            &mut written,
                            &mut format,
                            buf.as_mut_ptr().cast(),
                        );
                        if written > 0 && written <= byte_len {
                            buf.truncate(written as usize);
                            result = Some((format, buf));
                        }
                    }
                }
                (gl.delete_program)(program);
            }
        }
        for shader in shaders {
            (gl.delete_shader)(shader);
        }
        result
    }
}

pub(super) fn run(
    cache_root: &Path,
    corpus_path: &Path,
    major: u8,
    minor: u8,
    policy: Policy,
    check_only: bool,
) -> Result<CRudroidShaderCacheReport, String> {
    let (session, _report) = super::window::create_session_sized(640, 480, major, minor)
        .map_err(|e| format!("shader precompile session: {e}"))?;
    // SAFETY: `create_session_sized` leaves the primary GLES context current on this thread.
    let gl = unsafe { load_gl_procs()? };
    // SAFETY: active GLES context owned by `session`.
    let fingerprint = unsafe { query_fingerprint(&gl, policy) };
    if !fingerprint.supports_program_binary() || gl.get_program_binary.is_none() {
        return Ok(CRudroidShaderCacheReport {
            status: SHADER_CACHE_STATUS_UNSUPPORTED,
            total: 0,
            compiled: 0,
            cached: 0,
            failed: 0,
        });
    }
    let mut store = DiskStore::open(cache_root, fingerprint, 4096, 128 * 1024 * 1024)?;
    if check_only {
        let status = match store.check_corpus_stamp(corpus_path) {
            StampStatus::UpToDate => SHADER_CACHE_STATUS_OK,
            StampStatus::NeedsPrecompile(reason) => {
                rudroid_common::diagnostic!("[SHADER-CACHE] check: needs precompile ({reason})");
                SHADER_CACHE_STATUS_NEEDS_PRECOMPILE
            }
        };
        return Ok(CRudroidShaderCacheReport {
            status,
            total: 0,
            compiled: 0,
            cached: 0,
            failed: 0,
        });
    }

    let corpus = Corpus::load_file(corpus_path)?;
    let total = corpus.len();
    let mut compiled = 0usize;
    let mut cached = 0usize;
    let mut failed = 0usize;
    // SAFETY: active GLES context owned by `session`; dropped before `session`.
    let mut overlay = unsafe { ProgressOverlay::create(&gl, session.granted_version()) };
    if let Some(ov) = overlay.as_mut() {
        // SAFETY: `session` owns the live GLES context on this thread.
        unsafe { ov.present(&session, 0, total, true) };
    }
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(
        stdout,
        "SHADER_CACHE_PROGRESS done=0 total={total} compiled=0 cached=0 failed=0"
    );
    let _ = stdout.flush();

    for (idx, entry) in corpus.entries().iter().enumerate() {
        let key = entry.key();
        if store.has_valid_entry(&key) {
            cached += 1;
        } else {
            // SAFETY: active GLES context owned by `session` on this thread.
            match unsafe { compile_entry(&gl, entry) } {
                Some((format, bytes)) if store.save(&key, format, &bytes) => compiled += 1,
                _ => failed += 1,
            }
        }
        let done = idx + 1;
        if let Some(ov) = overlay.as_mut() {
            // SAFETY: `session` owns the live GLES context on this thread.
            unsafe { ov.present(&session, done, total, done == total) };
        }
        let _ = writeln!(
            stdout,
            "SHADER_CACHE_PROGRESS done={done} total={total} compiled={compiled} cached={cached} failed={failed}"
        );
        let _ = stdout.flush();
    }
    drop(overlay);
    store.write_corpus_stamp(corpus_path, total, compiled, cached, failed)?;
    Ok(CRudroidShaderCacheReport {
        status: SHADER_CACHE_STATUS_OK,
        total: total as u32,
        compiled: compiled as u32,
        cached: cached as u32,
        failed: failed as u32,
    })
}
