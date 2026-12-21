//! INPUT: PlayMaker IL2CPP metadata, reviewed method fingerprints and policy
//! OUTPUT: verified empty-event and clean-state fast paths with optional counters
//! POS: shared Unity hooks armed by a reviewed title at Il2cppReady
#![deny(unsafe_op_in_unsafe_fn)]
mod loop_count;
use crate::{gamepatch_support::install_detour, il2cpp::Il2cpp};
use rudroid_common::{arm64_detour::Original, host_api::HostApiV0};
use std::{
    ffi::c_void,
    sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        OnceLock,
    },
};

type Update = unsafe extern "C-unwind" fn(*mut c_void, *mut c_void);
static ORIGINAL: Original<Update> = Original::new();
static PLAN: OnceLock<Plan> = OnceLock::new();
static CALLS: AtomicUsize = AtomicUsize::new(0);
static EMPTY: AtomicUsize = AtomicUsize::new(0);

struct Plan {
    lists: [usize; 3],
    size: usize,
    skip: bool,
    probe: bool,
    version: usize,
    class: usize,
}

fn resolve(api: &Il2cpp, skip: bool, probe: bool, signature: u64) -> Option<(usize, Plan)> {
    let image = api.find_image("PlayMaker")?;
    let fsm = api.class_from_name(image, c"HutongGames.PlayMaker", c"Fsm")?;
    let method = api.unique_method(fsm, c"UpdateDelayedEvents", 0)?;
    if api.method_class(method)? != fsm
        || !api.ordinary_method(method)
        || !api.method_signature(method, false, &[], 1)
    {
        return None;
    }
    let mut lists = [0; 3];
    let mut common = None;
    for (i, name) in [c"delayedEvents", c"updateEvents", c"removeEvents"]
        .iter()
        .enumerate()
    {
        let field = api.field(fsm, name)?;
        let ty = api.field_type(field)?;
        let class = api.class_from_type(ty)?;
        let offset = api.field_offset(field)?;
        if api.field_parent(field)? != fsm
            || api.field_flags(field)? & 0x10 != 0
            || api.type_kind(ty)? != 0x15
            || api.type_byref(ty)?
            || api.class_namespace(class)? != "System.Collections.Generic"
            || api.class_name(class)? != "List`1"
            || common.is_some_and(|c| c != class)
            || offset < 16
            || offset % 8 != 0
            || lists.contains(&offset)
        {
            return None;
        }
        lists[i] = offset;
        common = Some(class);
    }
    let size_field = api.field(common?, c"_size")?;
    let ty = api.field_type(size_field)?;
    let size = api.field_offset(size_field)?;
    if api.field_flags(size_field)? & 0x10 != 0
        || api.type_kind(ty)? != 8
        || api.type_byref(ty)?
        || size < 16
        || size % 4 != 0
    {
        return None;
    }
    let version_field = api.field(common?, c"_version")?;
    let version = api.field_offset(version_field)?;
    let ty = api.field_type(version_field)?;
    let entry = api.method_entry(method)?;
    if crate::gamepatch_support::method_fingerprint::<480>(entry)? != signature
        || lists != [0xc8, 0xd0, 0xd8]
        || size != 24
        || version != 28
        || api.field_flags(version_field)? & 0x10 != 0
        || api.type_kind(ty)? != 8
        || api.type_byref(ty)?
    {
        return None;
    }
    Some((
        entry,
        Plan {
            lists,
            size,
            skip,
            probe,
            version,
            class: common?.as_ptr() as usize,
        },
    ))
}

// Only return version slots for distinct, exact List<T> instances. Never
// retain guest pointers in the process-wide policy or across a managed call.
unsafe fn empty_versions(receiver: *mut c_void, plan: &Plan) -> Option<[*mut u32; 3]> {
    if receiver.is_null() {
        return None;
    }
    let mut slots = [std::ptr::null_mut(); 3];
    for (i, offset) in plan.lists.iter().enumerate() {
        // SAFETY: resolve checked all reference and scalar field layouts.
        unsafe {
            let list = receiver.byte_add(*offset).cast::<*mut u8>().read();
            if list.is_null()
                || list.cast::<usize>().read() != plan.class
                || list.add(plan.size).cast::<i32>().read() != 0
            {
                return None;
            }
            let slot = list.add(plan.version).cast::<u32>();
            if slots.contains(&slot) {
                return None;
            }
            slots[i] = slot;
        }
    }
    Some(slots)
}

fn version_delta(before: [u32; 3], after: [u32; 3]) -> Option<[u32; 3]> {
    let delta = std::array::from_fn(|i| after[i].wrapping_sub(before[i]));
    matches!(delta, [0, 1 | 2, 1]).then_some(delta)
}

static DELTAS: OnceLock<Option<[u32; 3]>> = OnceLock::new();

unsafe extern "C-unwind" fn update(receiver: *mut c_void, info: *mut c_void) {
    let plan = PLAN.get().expect("plan published before detour");
    // SAFETY: synchronous callback on the owning Unity thread.
    let slots = unsafe { empty_versions(receiver, plan) };
    if plan.probe {
        let empty = slots.is_some();
        let calls = CALLS.fetch_add(1, Relaxed) + 1;
        if empty {
            EMPTY.fetch_add(1, Relaxed);
        }
        if calls.is_power_of_two() {
            eprintln!(
                "[playmaker] calls={calls} empty={} skip={}",
                EMPTY.load(Relaxed),
                plan.skip
            );
        }
    }
    let original = ORIGINAL.get().expect("published trampoline");
    // SAFETY: the pinned IL2CPP version keeps the receiver stationary;
    // only Int32 version fields are written, with the guest's wrapping semantics.
    unsafe {
        if let (true, Some(fields)) = (plan.skip, slots) {
            match DELTAS.get() {
                Some(Some(deltas)) => {
                    for (slot, delta) in fields.into_iter().zip(deltas) {
                        slot.write(slot.read().wrapping_add(*delta));
                    }
                    return;
                }
                None => {
                    // Clear and AddRange may invalidate enumerators even on
                    // empty lists. Observe the original once before skipping.
                    let before = fields.map(|p| p.read());
                    original(receiver, info);
                    let delta = empty_versions(receiver, plan)
                        .and_then(|after| version_delta(before, after.map(|p| p.read())));
                    if plan.probe {
                        eprintln!("[playmaker] empty versions={delta:?}");
                    }
                    let _ = DELTAS.set(delta);
                    return;
                }
                Some(None) => {}
            }
        }
        original(receiver, info);
    }
}

/// # Safety
/// Requires a pinned, quiescent ARM64 IL2CPP kit and reviewed method bodies.
/// State arrays and event lists must be owned by the Unity thread.
pub unsafe fn install(
    api: &Il2cpp,
    host: &HostApiV0,
    loop_signatures: [u64; 2],
    delayed_signature: u64,
) {
    let diagnostics = std::env::var("RUDROID_DIAGNOSTICS").as_deref() == Ok("1");
    let loops = diagnostics && host.config_bool(c"playmaker.probe_loop_count", false);
    let events = diagnostics && host.config_bool(c"playmaker.probe_delayed_events", false);
    let skip_loop = host.config_bool(c"playmaker.skip_clean_resets", false);
    let skip = host.config_bool(c"playmaker.skip_empty_delayed_events", false);
    if !events && (loops || skip_loop) {
        // SAFETY: same quiescent installation contract.
        unsafe { loop_count::install(api, loop_signatures, skip_loop, loops) };
    }
    if loops || (!events && !skip) {
        return;
    }
    let Some((entry, plan)) = resolve(api, skip, events, delayed_signature) else {
        if events {
            eprintln!("[playmaker] metadata mismatch; unchanged");
        }
        return;
    };
    if PLAN.set(plan).is_err() {
        return;
    }
    // SAFETY: caller owns installation; resolve checks the signature.
    let result = unsafe {
        install_detour(
            "delayed_events",
            "Fsm.UpdateDelayedEvents",
            entry,
            &ORIGINAL,
            update as Update,
        )
    };
    if events {
        eprintln!("[playmaker] installed={} skip={skip}", result.is_ok());
    }
}

#[cfg(test)]
#[path = "../tests/unit/playmaker.rs"]
mod tests;
