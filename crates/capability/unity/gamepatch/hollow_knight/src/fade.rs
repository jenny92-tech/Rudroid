//! INPUT: reviewed CameraFade ARM64 methods, explicit diagnostic policy
//! OUTPUT: counts repeated 1x1 uploads and optionally suppresses exact duplicates
//! POS: title-local experiment; never bypasses OnGUI, fade timing or draw calls
#![deny(unsafe_op_in_unsafe_fn)]
use super::{c_void, detour, lock, HostApiV0, Il2cpp, Mutex, Original, UpdateFn};
use rudroid_unity_common::gamepatch_support::method_fingerprint;
use std::sync::OnceLock;

// UnityEngine.Color is a homogeneous four-float aggregate on AArch64.
#[repr(C)]
#[derive(Copy, Clone, PartialEq)]
struct Color(f32, f32, f32, f32);
type Set = unsafe extern "C-unwind" fn(*mut c_void, Color, *mut c_void);
static SET: Original<Set> = Original::new();
static AWAKE: Original<UpdateFn> = Original::new();
enum Mode {
    Fixed(bool),
    Crossover(OnceLock<u64>),
}
static MODE: OnceLock<Mode> = OnceLock::new();

fn skip_now() -> bool {
    match MODE.get() {
        Some(Mode::Fixed(skip)) => *skip,
        Some(Mode::Crossover(start)) => rudroid_common::crossover::paired_window(start, "fade"),
        None => false,
    }
}
static CACHE: Mutex<Cache> = Mutex::new(Cache {
    last: None,
    calls: 0,
    repeated: 0,
});

struct Cache {
    // Identity only; never dereference or root an object from a prior callback.
    last: Option<(usize, usize, Color)>,
    calls: usize,
    repeated: usize,
}
impl Cache {
    fn begin(&mut self, owner: usize, texture: usize, color: Color) -> bool {
        let same = texture != 0 && self.last.take() == Some((owner, texture, color));
        self.calls += 1;
        self.repeated += same as usize;
        same
    }
}

unsafe extern "C-unwind" fn awake(this: *mut c_void, info: *mut c_void) {
    // Invalidate even when the allocator reuses both managed addresses.
    lock(&CACHE).last = None;
    // SAFETY: verified instance method on the owning thread.
    unsafe { AWAKE.get().expect("published Awake")(this, info) }
}

unsafe extern "C-unwind" fn set(this: *mut c_void, color: Color, info: *mut c_void) {
    let original = SET.get().expect("published SetScreenOverlayColor");
    // SAFETY: both offsets and the Color ABI are verified during installation.
    // A failed upload that unwinds must not populate the cache.
    unsafe {
        if this.is_null() {
            return original(this, color, info);
        }
        let texture = this.byte_add(0x20).cast::<usize>().read();
        let key = (this as usize, texture, color);
        let skip = skip_now();
        let same = {
            let mut cache = lock(&CACHE);
            let same = cache.begin(key.0, texture, color);
            if cache.calls.is_power_of_two() {
                eprintln!(
                    "[fade] calls={} repeated={} skip={skip}",
                    cache.calls, cache.repeated
                );
            }
            same
        };
        if same && skip {
            // Preserve the exact field write, including signed zero.
            this.byte_add(0x28).cast::<Color>().write(color);
        } else {
            original(this, color, info);
        }
        if texture != 0 {
            lock(&CACHE).last = Some(key);
        }
    }
}

fn resolve(api: &Il2cpp) -> Option<(usize, usize)> {
    let image = api.find_image("Assembly-CSharp")?;
    let class = api.class_from_name(image, c"", c"CameraFade")?;
    let core = api.find_image("UnityEngine.CoreModule")?;
    let color = api.class_from_name(core, c"UnityEngine", c"Color")?;
    let texture = api.class_from_name(core, c"UnityEngine", c"Texture2D")?;
    if api.value_layout(color)? != (16, 4) {
        return None;
    }
    for (name, offset, expected) in [
        (c"fadeTexture", 0x20, texture),
        (c"currentScreenOverlayColor", 0x28, color),
    ] {
        let f = api.field(class, name)?;
        let ty = api.field_type(f)?;
        if api.field_parent(f)? != class
            || api.field_flags(f)? & 0x10 != 0
            || api.field_offset(f)? != offset
            || api.type_byref(ty)?
            || api.class_from_type(ty)? != expected
        {
            return None;
        }
    }
    let method = |name, args: &[(i32, bool)]| {
        let m = api.unique_method(class, name, args.len() as u32)?;
        if api.method_class(m)? != class
            || !api.ordinary_method(m)
            || !api.method_signature(m, false, args, 1)
        {
            return None;
        }
        Some(m)
    };
    let setter = method(c"SetScreenOverlayColor", &[(0x11, false)])?;
    if api.class_from_type(api.method_param(setter, 0)?)? != color {
        return None;
    }
    let entry = api.method_entry(setter)?;
    let init = api.method_entry(method(c"Awake", &[])?)?;
    let draw = api.method_entry(method(c"OnGUI", &[])?)?;
    if method_fingerprint::<144>(init)? != 0x392b8b4b12a355d2
        || method_fingerprint::<476>(draw)? != 0x721bdf7258783593
        || method_fingerprint::<76>(entry)? != 0x8a176b96f88dab90
    {
        return None;
    }
    Some((init, entry))
}

/// # Safety
/// Both modules stay pinned; all targets are quiescent during publication.
/// This title owns the texture and invokes CameraFade on Unity's main thread.
pub(super) unsafe fn install(api: &Il2cpp, host: &HostApiV0) {
    if !host.config_bool(c"camera_fade.probe", false)
        || std::env::var("RUDROID_DIAGNOSTICS").as_deref() != Ok("1")
    {
        return;
    }
    let Some((init, entry)) = resolve(api) else {
        eprintln!("[fade] metadata mismatch");
        return;
    };
    let policy = if host.config_bool(c"camera_fade.crossover", false) {
        Mode::Crossover(OnceLock::new())
    } else {
        Mode::Fixed(host.config_bool(c"camera_fade.skip_repeated", false))
    };
    if MODE.set(policy).is_err() {
        return;
    }
    // SAFETY: checked both signatures. Never cache without lifecycle invalidation.
    unsafe {
        if detour(
            "fade_init",
            "CameraFade.Awake",
            init,
            &AWAKE,
            awake as UpdateFn,
        )
        .is_err()
        {
            return;
        }
        let result = detour(
            "fade_color",
            "CameraFade.SetScreenOverlayColor",
            entry,
            &SET,
            set as Set,
        );
        eprintln!("[fade] installed={}", result.is_ok());
    }
}
#[cfg(test)]
#[path = "../tests/unit/fade.rs"]
mod tests;
