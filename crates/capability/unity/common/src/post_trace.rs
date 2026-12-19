//! INPUT: checked Unity metadata and caller-selected image effect stages
//! OUTPUT: Graphics.Blit entries and sparse, per-thread diagnostic observations
//! POS: Unity diagnostics only. No hook installation, texture ownership or title policy.
#![forbid(unsafe_code)]
use crate::il2cpp::Il2cpp;
use std::{cell::Cell, ffi::c_void};
type P = *mut c_void;

/// Resolve the static copy, material and explicit-pass overloads in that order.
pub fn blit_entries(api: &Il2cpp) -> Option<[usize; 3]> {
    let core = api.find_image("UnityEngine.CoreModule")?;
    let rt = "UnityEngine.RenderTexture";
    let tex = "UnityEngine.Texture";
    let mat = "UnityEngine.Material";
    let g = api.class_from_name(core, c"UnityEngine", c"Graphics")?;
    let blit = |args: &[&str]| {
        api.method_entry(
            api.matching_checked_method(g, c"Blit", true, args, "System.Void")?
                .metadata(),
        )
    };
    Some([
        blit(&[tex, rt])?,
        blit(&[tex, rt, mat])?,
        blit(&[tex, rt, mat, "System.Int32"])?,
    ])
}

/// Observe the pool boundary. A released address may immediately be reused.
/// Never retain a managed pointer or assume that a later equal address is live.
pub fn release_entry(api: &Il2cpp) -> Option<usize> {
    let core = api.find_image("UnityEngine.CoreModule")?;
    let rt = api.class_from_name(core, c"UnityEngine", c"RenderTexture")?;
    let method = api.matching_checked_method(
        rt,
        c"ReleaseTemporary",
        true,
        &["UnityEngine.RenderTexture"],
        "System.Void",
    )?;
    api.method_entry(method.metadata())
}
pub fn record_release(texture: P) {
    let Scope {
        stage,
        count,
        sample,
    } = SCOPE.get();
    if sample {
        eprintln!("[post] release={stage} n={count} texture={texture:p}");
    }
}

#[derive(Clone, Copy, Default)]
struct Scope {
    stage: usize,
    count: usize,
    sample: bool,
}
thread_local! {
    static SCOPE: Cell<Scope> = const { Cell::new(Scope{stage:0,count:0,sample:false}) };
}
// A scope must be restored on its originating thread, including during unwind.
#[must_use]
pub struct Restore(Scope, std::marker::PhantomData<*mut ()>);
pub fn suppress() -> Restore {
    Restore(SCOPE.replace(Scope::default()), std::marker::PhantomData)
}
pub fn count() -> usize {
    SCOPE.get().count
}
pub fn sample_current() {
    SCOPE.set(Scope {
        sample: true,
        ..SCOPE.get()
    });
}
impl Drop for Restore {
    fn drop(&mut self) {
        SCOPE.set(self.0);
    }
}
pub fn enter<const N: usize>(counts: &Cell<[usize; N]>, stage: usize, a: P, b: P) -> Restore {
    let mut n = counts.get();
    // An unknown stage must not attribute its blits to an enclosing effect.
    let Some(counter) = n.get_mut(stage) else {
        return suppress();
    };
    *counter = counter.saturating_add(1);
    counts.set(n);
    let count = n[stage];
    let sample = count <= 3 || count.is_power_of_two();
    if sample {
        eprintln!("[post] stage={stage} n={count} src={a:p} second={b:p}");
    }
    Restore(
        SCOPE.replace(Scope {
            stage,
            count,
            sample,
        }),
        std::marker::PhantomData,
    )
}
pub fn record(src: P, dst: P, mat: P, pass: i32) {
    let Scope {
        stage,
        count,
        sample,
    } = SCOPE.get();
    if sample {
        eprintln!("[post] blit={stage} n={count} src={src:p} dst={dst:p} mat={mat:p} pass={pass}");
    }
}
#[cfg(test)]
#[path = "../tests/unit/post_trace.rs"]
mod tests;
