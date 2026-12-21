//! INPUT: verified IL2CPP state-update and reset bodies, diagnostic policy
//! OUTPUT: no-op update counts, optional skip for fully clean state arrays
//! POS: PlayMaker fast path, never assumes an OnEnter hook sees all mutations
use super::{c_void, install_detour, AtomicUsize, Il2cpp, OnceLock, Original, Relaxed, Update};
use crate::gamepatch_support::method_fingerprint as fingerprint;

static ORIGINAL: Original<Update> = Original::new();
static SKIP: OnceLock<(bool, bool)> = OnceLock::new();
static CALLS: AtomicUsize = AtomicUsize::new(0);
static CLEAN: AtomicUsize = AtomicUsize::new(0);
static STATES: AtomicUsize = AtomicUsize::new(0);

fn resolve(api: &Il2cpp, signatures: [u64; 2]) -> Option<usize> {
    let image = api.find_image("PlayMaker")?;
    let fsm = api.class_from_name(image, c"HutongGames.PlayMaker", c"Fsm")?;
    let state = api.class_from_name(image, c"HutongGames.PlayMaker", c"FsmState")?;
    for (class, name, offset, kind) in [
        (fsm, c"states", 0x40, 0x1d),
        (fsm, c"switchToState", 0xf8, 0x12),
        (fsm, c"<EventTarget>k__BackingField", 0x138, 0x12),
        (state, c"<loopCount>k__BackingField", 0x88, 8),
    ] {
        let field = api.field(class, name)?;
        let ty = api.field_type(field)?;
        if api.field_parent(field)? != class
            || api.field_offset(field)? != offset
            || api.field_flags(field)? & 0x10 != 0
            || api.type_byref(ty)?
            || api.type_kind(ty)? != kind
        {
            return None;
        }
        if kind == 0x1d && api.type_name(ty)? != "HutongGames.PlayMaker.FsmState[]" {
            return None;
        }
    }
    let entry = |class, name| {
        let m = api.unique_method(class, name, 0)?;
        if api.method_class(m)? != class
            || !api.ordinary_method(m)
            || !api.method_signature(m, false, &[], 1)
        {
            return None;
        }
        api.method_entry(m)
    };
    let update = entry(fsm, c"UpdateStateChanges")?;
    let reset = entry(state, c"ResetLoopCount")?;
    if [fingerprint::<280>(update)?, fingerprint::<8>(reset)?] != signatures {
        return None;
    }
    Some(update)
}

// Only valid for the verified ARM64 receiver, vector and state layout.
// No guest calls, allocation, or retained object references in the scan.
pub(super) unsafe fn clean_states(this: *mut c_void) -> Option<usize> {
    if this.is_null() {
        return None;
    }
    // SAFETY: metadata and both method bodies verify the offsets and widths.
    // The synchronous update owns the live array and all its states.
    unsafe {
        if !this.byte_add(0xf8).cast::<*const u8>().read().is_null()
            || !this.byte_add(0x138).cast::<*const u8>().read().is_null()
        {
            return None;
        }
        let array = this.byte_add(0x40).cast::<*const u8>().read();
        if array.is_null() {
            return None;
        }
        let len = array.add(0x18).cast::<usize>().read();
        if len > 4096 {
            return None;
        }
        for i in 0..len {
            let state = array.add(0x20).cast::<*const u8>().add(i).read();
            if state.is_null() || state.add(0x88).cast::<i32>().read() != 0 {
                return None;
            }
        }
        Some(len)
    }
}

unsafe extern "C-unwind" fn update(this: *mut c_void, info: *mut c_void) {
    // SAFETY: the receiver is live for the duration of the instance call.
    let clean = unsafe { clean_states(this) };
    let &(skip, probe) = SKIP.get().expect("published policy");
    if probe {
        let count = CALLS.fetch_add(1, Relaxed) + 1;
        if let Some(n) = clean {
            CLEAN.fetch_add(1, Relaxed);
            STATES.fetch_add(n, Relaxed);
        }

        if count.is_power_of_two() {
            eprintln!(
                "[loop-count] calls={count} clean={} states={} skip={skip}",
                CLEAN.load(Relaxed),
                STATES.load(Relaxed)
            );
        }
    }
    if !skip || clean.is_none() {
        // SAFETY: the original instance method has the checked void ABI.
        unsafe { ORIGINAL.get().expect("published trampoline")(this, info) };
    }
}

pub(super) unsafe fn install(api: &Il2cpp, signatures: [u64; 2], skip: bool, probe: bool) {
    let Some(entry) = resolve(api, signatures) else {
        if probe {
            eprintln!("[loop-count] unverified build or metadata; unchanged");
        }
        return;
    };
    if SKIP.set((skip, probe)).is_err() {
        return;
    }
    // SAFETY: caller owns the quiescent installation phase.
    let result = unsafe {
        install_detour(
            "loop_count",
            "Fsm.UpdateStateChanges",
            entry,
            &ORIGINAL,
            update as Update,
        )
    };
    if probe {
        eprintln!("[loop-count] installed={} skip={skip}", result.is_ok());
    }
}
