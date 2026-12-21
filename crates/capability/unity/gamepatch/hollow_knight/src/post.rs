//! INPUT: explicitly requested HK image-effect and Graphics.Blit diagnostic
//! OUTPUT: bounded per-stage render target and pass observations
//! POS: checks actual camera routing before considering fused shaders
#![deny(unsafe_op_in_unsafe_fn)]
use super::{c_void, detour, HostApiV0, Il2cpp, Original};
use std::{cell::Cell, sync::OnceLock};
static BLUR: OnceLock<OnceLock<u64>> = OnceLock::new();
static INSTALLED: OnceLock<[bool; 7]> = OnceLock::new();
type P = *mut c_void;
type Effect = unsafe extern "C-unwind" fn(P, P, P, P);
type Release = unsafe extern "C-unwind" fn(P, P);
static RELEASE: Original<Release> = Original::new();
unsafe extern "C-unwind" fn release(texture: P, info: P) {
    post_trace::record_release(texture);
    // SAFETY: checked static void ReleaseTemporary(RenderTexture). Always forward once.
    unsafe { RELEASE.get().expect("published release")(texture, info) }
}
type Plain = unsafe extern "C-unwind" fn(P, P, P);
type WithPass = unsafe extern "C-unwind" fn(P, P, P, i32, P);
static BLOOM: Original<Effect> = Original::new();
static CURVES: Original<Effect> = Original::new();
static LIGHT: Original<Effect> = Original::new();
static DISPLAY: Original<Effect> = Original::new();
static COPY: Original<Plain> = Original::new();
static MATERIAL: Original<Effect> = Original::new();
static PASS: Original<WithPass> = Original::new();

use rudroid_unity_common::post_trace::{self, record};
thread_local! {
    static COUNTS: Cell<[usize;4]> = const {Cell::new([0;4])};
}
fn enter(stage: usize, a: P, b: P) -> post_trace::Restore {
    COUNTS.with(|counts| post_trace::enter(counts, stage, a, b))
}
macro_rules! stage {
    ($name:ident,$slot:ident,$idx:expr) => {
        unsafe extern "C-unwind" fn $name(this: P, a: P, b: P, info: P) {
            let _restore = enter($idx, a, b);
            // SAFETY: four reference-sized arguments, exact types verified below.
            unsafe { $slot.get().expect("published effect")(this, a, b, info) }
        }
    };
}
struct RestoreBlur(*mut i32);
impl Drop for RestoreBlur {
    fn drop(&mut self) {
        // SAFETY: guard is local to the synchronous pinned receiver callback.
        unsafe {
            self.0.write(2);
        }
    }
}
unsafe fn reduce(slot: *mut i32) -> Option<RestoreBlur> {
    // SAFETY: verified nonstatic Int32 field on the live bloom instance.
    if unsafe { slot.read() } != 2 {
        return None;
    }
    unsafe {
        slot.write(1);
    }
    Some(RestoreBlur(slot))
}
unsafe extern "C-unwind" fn bloom(this: P, a: P, b: P, info: P) {
    let _restore = enter(0, a, b);
    if post_trace::count() == 1 {
        eprintln!("[post] hooks={:?}", INSTALLED.get());
    }
    let _blur = BLUR.get().and_then(|start| {
        let active = rudroid_common::crossover::paired_window(start, "post");
        if post_trace::count() % 40 == 0 {
            post_trace::sample_current();
        }
        if active && !this.is_null() {
            // SAFETY: verified build, exact instance field and Unity-thread ownership.
            unsafe { reduce(this.byte_add(0x2c).cast()) }
        } else {
            None
        }
    });
    // SAFETY: unchanged receiver and arguments of checked OnRenderImage.
    unsafe { BLOOM.get().expect("published bloom")(this, a, b, info) }
}

fn verified_blur(api: &Il2cpp, entry: usize) -> Option<()> {
    let image = api.find_image("Assembly-CSharp")?;
    let class = api.class_from_name(
        image,
        c"UnityStandardAssets.ImageEffects",
        c"BloomOptimized",
    )?;
    let field = api.field(class, c"blurIterations")?;
    let ty = api.field_type(field)?;
    (api.field_parent(field)? == class
        && api.field_flags(field)? & 0x10 == 0
        && api.field_offset(field)? == 0x2c
        && api.type_kind(ty)? == 8
        && !api.type_byref(ty)?
        && rudroid_unity_common::gamepatch_support::method_fingerprint::<992>(entry)?
            == 0x227b75b528b44ebc)
        .then_some(())
}
stage!(curves, CURVES, 1);
stage!(light, LIGHT, 2);
stage!(display, DISPLAY, 3);

unsafe extern "C-unwind" fn copy(a: P, b: P, info: P) {
    record(a, b, std::ptr::null_mut(), -1);
    // SAFETY: unchanged arguments of the checked static overload.
    unsafe { COPY.get().expect("published copy")(a, b, info) }
}
unsafe extern "C-unwind" fn material(a: P, b: P, m: P, info: P) {
    // This overload delegates to the four-argument overload. Count once.
    record(a, b, m, -1);
    let _restore = post_trace::suppress();
    // SAFETY: unchanged arguments of the checked static overload.
    unsafe { MATERIAL.get().expect("published material")(a, b, m, info) }
}
unsafe extern "C-unwind" fn pass(a: P, b: P, m: P, i: i32, info: P) {
    record(a, b, m, i);
    // SAFETY: unchanged arguments of the checked static overload.
    unsafe { PASS.get().expect("published pass")(a, b, m, i, info) }
}

fn resolve(api: &Il2cpp) -> Option<[usize; 7]> {
    let game = api.find_image("Assembly-CSharp")?;
    let [copy, material, pass] = post_trace::blit_entries(api)?;
    let rt = "UnityEngine.RenderTexture";
    let mat = "UnityEngine.Material";
    let fx = c"UnityStandardAssets.ImageEffects";
    let image = |ns, class, method, second| {
        let c = api.class_from_name(game, ns, class)?;
        let m = api.matching_checked_method(c, method, false, &[rt, second], "System.Void")?;
        api.method_entry(m.metadata())
    };
    let entries = [
        image(fx, c"BloomOptimized", c"OnRenderImage", rt)?,
        image(fx, c"ColorCorrectionCurves", c"OnRenderImage", rt)?,
        image(c"", c"BrightnessEffect", c"OnRenderImage", rt)?,
        image(c"", c"GameCameraTextureDisplay", c"UpdateDisplay", mat)?,
        copy,
        material,
        pass,
    ];
    entries
        .iter()
        .enumerate()
        .all(|(i, x)| !entries[..i].contains(x))
        .then_some(entries)
}

/// # Safety
/// All targets are quiescent and mapped for the process lifetime.
pub(super) unsafe fn install(api: &Il2cpp, host: &HostApiV0) {
    if !host.config_bool(c"hk_post.trace", false)
        || std::env::var("RUDROID_DIAGNOSTICS").as_deref() != Ok("1")
    {
        return;
    }
    let Some(e) = resolve(api) else {
        eprintln!("[post] metadata mismatch");
        return;
    };
    // SAFETY: method identities, signatures and overloads checked above.
    let paired =
        host.config_bool(c"hk_post.blur_crossover", false) && verified_blur(api, e[0]).is_some();
    // Optional observation must never change the blur experiment's eligibility.
    let release_target = post_trace::release_entry(api).filter(|addr| !e.contains(addr));
    // Partial installation only observes. No change without every hook.
    unsafe {
        let ok = [
            detour("post", "Bloom", e[0], &BLOOM, bloom as Effect).is_ok(),
            detour("post", "Curves", e[1], &CURVES, curves as Effect).is_ok(),
            detour("post", "Brightness", e[2], &LIGHT, light as Effect).is_ok(),
            detour("post", "Display", e[3], &DISPLAY, display as Effect).is_ok(),
            detour("post", "Blit2", e[4], &COPY, copy as Plain).is_ok(),
            detour("post", "Blit3", e[5], &MATERIAL, material as Effect).is_ok(),
            detour("post", "Blit4", e[6], &PASS, pass as WithPass).is_ok(),
        ];
        let pool = release_target.is_some_and(|entry| {
            detour(
                "post",
                "ReleaseTemporary",
                entry,
                &RELEASE,
                release as Release,
            )
            .is_ok()
        });
        eprintln!("[post] release_hook={pool}");
        let _ = INSTALLED.set(ok);
        if paired && ok.iter().all(|&x| x) {
            let _ = BLUR.set(OnceLock::new());
        }
        eprintln!("[post] installed={ok:?}");
    }
}
#[cfg(test)]
#[path = "../tests/unit/post.rs"]
mod tests;
