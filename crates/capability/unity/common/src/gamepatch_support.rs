//! INPUT:  typed detour slots, hook entries and config readers
//! OUTPUT:  shared detour installation, InstallEvent and config override helpers
//! POS:    common installation boundary and reporting vocabulary for title patches
//! Ticket 87 Phase B: the shared gamepatch reporting vocabulary. The two
//! Title gamepatches (hollow_knight, silksong) carry identical
//! InstallEvent/report semantics — only their hook sets differ (which stays
//! per-Title per card 87's "extract only the consistent parts" rule).
#![deny(unsafe_op_in_unsafe_fn)]

use rudroid_common::arm64_detour::{HookFn, InstalledDetour, Original};

// Refuse unknown instruction sequences: managed signatures alone cannot verify side effects.
pub fn method_fingerprint<const N: usize>(entry: usize) -> Option<u64> {
    use std::{fs::File, os::unix::fs::FileExt};
    let mut bytes = [0; N];
    File::open("/proc/self/mem")
        .ok()?
        .read_exact_at(&mut bytes, entry as u64)
        .ok()?;
    Some(bytes.iter().fold(0xcbf29ce484222325u64, |hash, &b| {
        (hash ^ u64::from(b)).wrapping_mul(0x100000001b3)
    }))
}

/// Install and publish a typed original, converting failure into a report.
///
/// # Safety
/// The entry is mapped with type `F`; both modules remain mapped for every
/// call. No thread executes the target through installation and publication.
pub unsafe fn install_detour<F: HookFn>(
    behavior: &'static str,
    target: &str,
    entry: usize,
    original: &Original<F>,
    destination: F,
) -> Result<InstalledDetour, InstallEvent> {
    // SAFETY: caller's mapped-code, matching ABI and publication contract.
    unsafe { original.install(entry, destination) }.map_err(|error| InstallEvent::DetourFailed {
        behavior,
        target: target.to_owned(),
        reason: error.to_string(),
    })
}

/// Outcome of one hook install, reported by both Title gamepatches
/// (reference `post_init` per-hook logging, structured).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallEvent {
    /// Detour installed.
    Installed {
        behavior: &'static str,
        target: String,
        shape: rudroid_common::arm64_detour::HookShape,
    },
    /// Target named by config does not resolve in the guest metadata.
    TargetMissing {
        behavior: &'static str,
        target: String,
    },
    /// Config switch off — nothing attempted.
    Skipped { behavior: &'static str, reason: &'static str },
    /// Detour installation failed (target left intact).
    DetourFailed {
        behavior: &'static str,
        target: String,
        reason: String,
    },
}

impl InstallEvent {
    /// One human-readable line, matching both gamepatches' log format.
    pub fn log_line(&self) -> String {
        match self {
            InstallEvent::Installed { behavior, target, shape } => {
                format!("hook installed: {behavior} target={target} shape={shape:?}")
            }
            InstallEvent::TargetMissing { behavior, target } => {
                format!("target missing: {behavior} target={target} (native behavior kept)")
            }
            InstallEvent::Skipped { behavior, reason } => {
                format!("hook skipped: {behavior} ({reason}) — no detour installed")
            }
            InstallEvent::DetourFailed { behavior, target, reason } => {
                format!("hook failed: {behavior} target={target}: {reason}")
            }
        }
    }
}

/// Config override primitive (ticket 87 Phase C): `reader(new_key)` wins;
/// if the new key yields nothing, `reader(legacy_key)` is tried; if that
/// yields nothing too, `default`. Generic over the read result so typed
/// consumers keep their exact fallback semantics — `None` means "this key
/// carries no usable value" (missing, or present with a non-convertible
/// value), which is precisely the chain-through rule `HostConfig::get_bool`
/// applies to a present-but-wrong-type value. Implemented as a closure over
/// the config so common keeps no host-config dependency (host-config
/// depends on common).
pub fn override_setting<T>(
    mut reader: impl FnMut(&str) -> Option<T>,
    new_key: &str,
    legacy_key: &str,
    default: T,
) -> T {
    if let Some(value) = reader(new_key) {
        return value;
    }
    if let Some(value) = reader(legacy_key) {
        return value;
    }
    default
}

#[cfg(test)]
#[path = "../tests/unit/gamepatch_support.rs"]
mod tests;

/// An owner-thread recursion guard for native callbacks. Each independent
/// callback family supplies its own thread-local busy flag.
pub struct ReentryGuard {
    flag: &'static std::thread::LocalKey<std::cell::Cell<bool>>,
    owner: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl ReentryGuard {
    pub fn enter(flag: &'static std::thread::LocalKey<std::cell::Cell<bool>>) -> Option<Self> {
        let busy = flag.try_with(|value| value.replace(true)).ok()?;
        (!busy).then(|| Self { flag, owner: std::marker::PhantomData })
    }
}

impl Drop for ReentryGuard {
    fn drop(&mut self) {
        let _ = self.flag.try_with(|value| value.set(false));
    }
}

/// First-thread owner gate shared by Unity player-thread callbacks
/// (`UnityFrame` / `UnityMaintenance` / `UnityStopping`).
pub struct OwnerThread {
    owner: std::sync::Mutex<Option<std::thread::ThreadId>>,
}

impl OwnerThread {
    pub const fn new() -> Self {
        Self {
            owner: std::sync::Mutex::new(None),
        }
    }

    /// Pin ownership to the calling thread if unclaimed; return `true` iff the
    /// calling thread is the owner.
    pub fn claim_or_match(&self) -> bool {
        let current = std::thread::current().id();
        let mut owner = self.owner.lock().unwrap_or_else(|p| p.into_inner());
        match *owner {
            Some(id) => id == current,
            None => {
                *owner = Some(current);
                true
            }
        }
    }

    pub fn lock(
        &self,
    ) -> std::sync::LockResult<std::sync::MutexGuard<'_, Option<std::thread::ThreadId>>> {
        self.owner.lock()
    }
}
