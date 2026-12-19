//! INPUT:  legacy patch/HUD configuration, pinned Host API and initialized IL2CPP metadata
//! OUTPUT:  il2cpp_patch descriptor, checked configured native patches and Il2cppReady lifecycle
//! POS:    installs common's rooted generic patches/HUD/TouchManager adapters in the pre-game window
//!
//! Up to eight legacy [[il2cpp_patch]] entries execute after successful il2cpp_init.
//! Named [il2cpp_hooks] remain a library mechanism supplied with addresses by callers.
//! Method overloads, every parameter/return type, field metadata and exact Unity
//! GC-handle ABI are checked before installation; unsupported shapes are rejected.
//! Common's AAPCS64 bridge preserves mixed scalar/reference arguments and unwind
//! frames. No arbitrary eight-integer function cast or raw configured field write
//! is used. Backing code/metadata stays process-pinned; target entries must remain
//! idle through the startup installation window. UnityStopping cancels extra work.
//! il2cpp_init remains redirected after its one-shot ready broadcast; no runtime
//! prologue restore occurs while guest threads can execute code.

use rudroid_common::arm64_detour::{self as arm64, Original};

/// Redirect shape of an installed detour (re-exported for diagnostics/tests).
pub use arm64::HookShape;

use std::collections::BTreeMap;
use std::ffi::{c_char, c_int, c_void};

use rudroid_common::registry::RudroidModuleEvent;
use rudroid_common::Kind;
use rudroid_common::ModuleKind;
use rudroid_common::host_api::{HostApiV0, HOST_API_VERSION};
use rudroid_host_config::HostConfig;

mod configured;
mod tck;
mod layout_config;

rudroid_common::declare_descriptor!("il2cpp_patch", Kind::Runtime);

/// Patch cap: up to 30 configured native rules (leaving 2 gateway slots for HUD/Touch).
pub const MAX_PATCHES: usize = 30;

/// Config key of the legacy table (reference plugin reads the same name).
const PATCH_KEY: &str = "il2cpp_patch";

/// Supported declarative L1 native rule modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchMode {
    Scale,
    Freeze,
    ForceReturn,
    Trace,
    Bypass,
    TempOverride,
    StringFallback,
    SetHfa,
}

impl PatchMode {
    /// Named modes only; anything else — including a missing or unreadable
    /// key — stays `Scale`, exactly like the reference default.
    pub fn parse(mode: &str) -> PatchMode {
        match mode {
            "freeze" => PatchMode::Freeze,
            "force_return" => PatchMode::ForceReturn,
            "trace" => PatchMode::Trace,
            "bypass" => PatchMode::Bypass,
            "temp_override" => PatchMode::TempOverride,
            "string_fallback" => PatchMode::StringFallback,
            "set_hfa" => PatchMode::SetHfa,
            _ => PatchMode::Scale,
        }
    }
}

/// Raw `il2cpp_patch.<index>.*` leaf values as read from a config source,
/// before the validity filter. Defaults are the reference getter fallbacks.
#[derive(Debug, Clone, PartialEq)]
struct PatchFields {
    assembly: String,
    namespace: String,
    class: String,
    method: String,
    argument_count: i64,
    object_argument: i64,
    field: i64,
    field_name: String,
    multiplier: f64,
    mode: String,
    source_field: i64,
    source_field_name: String,
    value: f64,
    expected: Option<f64>,
    restore_after_call: bool,
    field_type: String,
    match_string: String,
    fallback_string: String,
    hfa_values: Option<([f32; 4], usize)>,
    enabled: bool,
}

impl PatchFields {
    fn read(config: &impl rudroid_common::config_reader::ConfigReader, index: usize) -> PatchFields {
        let key = |field: &str| format!("{PATCH_KEY}.{index}.{field}");
        let setval = config.number(&key("setval"), f64::NAN);
        let value = if setval.is_finite() {
            setval
        } else {
            let alias = config.number(&key("value"), f64::NAN);
            if alias.is_finite() { alias } else { 0.0 }
        };
        let expected_raw = config.number(&key("expected"), f64::NAN);
        let expected = expected_raw.is_finite().then_some(expected_raw);
        let field_name = config.text(&key("field_name"), "");
        let default_type = if field_name.is_empty() { "f32" } else { "auto" };
        let mut hfa_arr = [0.0f32; 4];
        let mut hfa_len = 0usize;
        for lane in 0..4 {
            let v = config.number(&format!("{PATCH_KEY}.{index}.hfa.{lane}"), f64::NAN);
            if !v.is_finite() {
                break;
            }
            hfa_arr[lane] = v as f32;
            hfa_len += 1;
        }
        let hfa_values = (hfa_len > 0).then_some((hfa_arr, hfa_len));
        let mode = config.text(&key("mode"), "scale");
        let default_arg = if mode == "set_hfa" { -1 } else { 0 };
        PatchFields {
            assembly: config.text(&key("assembly"), "Assembly-CSharp"),
            namespace: config.text(&key("namespace"), ""),
            class: config.text(&key("class"), ""),
            method: config.text(&key("method"), ""),
            argument_count: config.integer(&key("argc"), 0),
            object_argument: config.integer(&key("arg"), default_arg),
            field: config.integer(&key("field"), -1),
            field_name,
            multiplier: config.number(&key("mult"), 1.0),
            mode,
            source_field: config.integer(&key("src_field"), -1),
            source_field_name: config.text(&key("src_field_name"), ""),
            value,
            expected,
            restore_after_call: config.boolean(&key("restore_after_call"), false),
            field_type: config.text(&key("type"), default_type),
            match_string: config.text(&key("match_string"), ""),
            fallback_string: config.text(&key("fallback_string"), ""),
            hfa_values,
            enabled: config.boolean(&key("enabled"), true),
        }
    }
}

/// One validated `[[il2cpp_patch]]` request. Resolution (assembly image -> class ->
/// method/field) happens on `Il2cppReady` against live guest metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct PatchRequest {
    /// Stable id: the config index it was read from (`il2cpp_patch.<n>`).
    pub id: String,
    pub assembly: String,
    pub namespace: String,
    pub class: String,
    pub method: String,
    pub argument_count: i64,
    /// Which argument carries the target object/string (`arg`, -1 = this/x0).
    pub object_argument: i64,
    pub field: i64,
    pub field_name: Option<String>,
    pub multiplier: f64,
    pub mode: PatchMode,
    pub source_field: i64,
    pub source_field_name: Option<String>,
    pub value: f64,
    pub expected: Option<f64>,
    pub restore_after_call: bool,
    /// `type = "i32"` / `"bool"` / `"f32"` / `"auto"`.
    pub field_type: String,
    /// Backwards-compatible flag (`field_type == "i32"`).
    pub integer_field: bool,
    pub match_string: Option<String>,
    pub fallback_string: Option<String>,
    pub hfa_values: Option<([f32; 4], usize)>,
}

impl PatchRequest {
    /// Validity filter: drops disabled, malformed, or incomplete entries cleanly.
    fn from_fields(id: String, fields: PatchFields) -> Option<PatchRequest> {
        let mode = PatchMode::parse(&fields.mode);
        let has_field = fields.field >= 0 || !fields.field_name.is_empty();
        let field_required = matches!(
            mode,
            PatchMode::Scale | PatchMode::Freeze | PatchMode::TempOverride
        );
        let string_fallback_invalid = mode == PatchMode::StringFallback
            && (fields.match_string.is_empty() || fields.fallback_string.is_empty());
        let hfa_invalid = mode == PatchMode::SetHfa && fields.hfa_values.is_none();
        if !fields.enabled
            || fields.class.is_empty()
            || fields.method.is_empty()
            || fields.argument_count < 0
            || fields.argument_count > 6
            || (field_required && !has_field)
            || string_fallback_invalid
            || hfa_invalid
            || fields.object_argument < -1
            || fields.object_argument > 6
            || (mode == PatchMode::Scale && fields.multiplier == 1.0)
        {
            return None;
        }
        let integer_field = fields.field_type == "i32";
        Some(PatchRequest {
            id,
            assembly: fields.assembly,
            namespace: fields.namespace,
            class: fields.class,
            method: fields.method,
            argument_count: fields.argument_count,
            object_argument: fields.object_argument,
            field: fields.field,
            field_name: (!fields.field_name.is_empty()).then_some(fields.field_name),
            multiplier: fields.multiplier,
            mode,
            source_field: fields.source_field,
            source_field_name: (!fields.source_field_name.is_empty())
                .then_some(fields.source_field_name),
            value: fields.value,
            expected: fields.expected,
            restore_after_call: fields.restore_after_call,
            field_type: fields.field_type,
            integer_field,
            match_string: (!fields.match_string.is_empty()).then_some(fields.match_string),
            fallback_string: (!fields.fallback_string.is_empty())
                .then_some(fields.fallback_string),
            hfa_values: fields.hfa_values,
        })
    }
}

/// One configured named hook: id plus the guest symbol it targets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookRequest {
    pub id: String,
    /// Symbol name to resolve in the guest il2cpp module.
    pub symbol: String,
    /// Resolved guest address (0 = unresolved).
    pub address: usize,
}

/// Registry of hook requests: legacy `[[il2cpp_patch]]` patches plus the
/// `[il2cpp_hooks]` named-symbol table. BTreeMap keeps the named-hook
/// iteration order stable for deterministic install sequences.
#[derive(Debug, Default, Clone)]
pub struct HookRegistry {
    entries: BTreeMap<String, HookRequest>,
    patches: Vec<PatchRequest>,
    /// Total `[[il2cpp_patch]]` entries in the config, including ones the
    /// filter dropped or the cap truncated (reference logs the difference).
    configured_patches: usize,
}

impl HookRegistry {
    /// Registry from a parsed Host Config. Both dialects are read and both
    /// take effect; an absent table simply contributes nothing (a config
    /// with no IL2CPP hooks at all stays a legal, empty registry).
    pub fn from_config(config: &HostConfig) -> HookRegistry {
        let mut registry = HookRegistry::default();
        // Deterministic order: TOML tables preserve insertion order (toml
        // crate keeps it); sort anyway to stay stable across readers.
        if let Some(section) =
            config.table().get("il2cpp_hooks").and_then(|v| v.as_table())
        {
            let mut keys: Vec<&String> = section.keys().collect();
            keys.sort();
            for key in keys {
                if let Some(symbol) = section.get(key).and_then(|v| v.as_str()) {
                    registry.register_request(key, symbol);
                }
            }
        }
        let configured = config.array_size(PATCH_KEY);
        registry.configured_patches = configured;
        for index in 0..configured {
            // The reference loop stops once its eight slots are full, so the
            // cap counts VALID patches; overflow is reported by the caller.
            if registry.patches.len() == MAX_PATCHES {
                break;
            }
            let fields = PatchFields::read(config, index);
            if let Some(request) = PatchRequest::from_fields(
                format!("{PATCH_KEY}.{index}"),
                fields,
            ) {
                registry.patches.push(request);
            }
        }
        registry
    }

    /// Registry read through the Host API v0 config getters themselves —
    /// the reference plugin's consumption path. Only the legacy array table
    /// is visible here: the FFI surface has no table enumeration, so the
    /// named `[il2cpp_hooks]` dialect is a HostConfig-object concern.
    pub fn from_host_api(api: &HostApiV0) -> HookRegistry {
        let mut registry = HookRegistry::default();
        let configured = api.config_len(c"il2cpp_patch") as usize;
        registry.configured_patches = configured;
        for index in 0..configured {
            if registry.patches.len() == MAX_PATCHES {
                break;
            }
            let fields = PatchFields::read(api, index);
            if let Some(request) = PatchRequest::from_fields(
                format!("{PATCH_KEY}.{index}"),
                fields,
            ) {
                registry.patches.push(request);
            }
        }
        registry
    }

    pub fn register_request(&mut self, id: &str, symbol: &str) {
        self.entries.insert(
            id.to_owned(),
            HookRequest {
                id: id.to_owned(),
                symbol: symbol.to_owned(),
                address: 0,
            },
        );
    }

    /// Resolve a named hook id to a guest address (runtime callback).
    /// Returns the previous address when the hook was already resolved.
    pub fn resolve(&mut self, id: &str, address: usize) -> Result<usize, HookError> {
        let entry = self
            .entries
            .get_mut(id)
            .ok_or_else(|| HookError::UnknownHook(id.to_owned()))?;
        let previous = entry.address;
        entry.address = address;
        Ok(previous)
    }

    pub fn get(&self, id: &str) -> Option<&HookRequest> {
        self.entries.get(id)
    }

    /// Number of named `[il2cpp_hooks]` requests (legacy patches are
    /// counted by `patches`).
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.patches.is_empty()
    }

    /// Validated legacy patch requests, in config order.
    pub fn patches(&self) -> &[PatchRequest] {
        &self.patches
    }

    /// Total `[[il2cpp_patch]]` entries seen in the config.
    pub fn configured_patches(&self) -> usize {
        self.configured_patches
    }

    /// Install a REAL inline-code detour at the named hook's resolved
    /// address (ticket 51): the entry word is overwritten with a real branch
    /// — straight to `destination` when it sits within ±128 MiB, otherwise
    /// into a near trampoline page carrying the absolute veneer — and the
    /// covered original word moves into a trampoline, so `Detour::original`
    /// is the callable original function.
    /// Refuses unresolved hooks (mechanism, not offsets: the caller
    /// resolves) and unsupported prologues with an explicit error, leaving
    /// the target intact. Legacy patches are NOT applied here — their
    /// targets come from the guest IL2CPP runtime.
    ///
    /// Contract: `address` must be a 4-byte-aligned guest code entry in pages
    /// this process owns, and no other thread may execute the entry word
    /// itself during the install (the C++ oracle's contract). The patch
    /// window keeps execute permission (`RWX`, then sealed `RX`), so other
    /// threads running code on the same page are unaffected.
    ///
    /// # Safety
    /// See the contract above; patching foreign or concurrently-executing
    /// code crashes the process, like any hook installer.
    #[cfg(all(target_arch = "aarch64", target_os = "linux"))]
    pub unsafe fn apply_detour(
        &self,
        id: &str,
        destination: usize,
    ) -> Result<Detour, HookError> {
        let entry = self
            .entries
            .get(id)
            .ok_or_else(|| HookError::UnknownHook(id.to_owned()))?;
        if entry.address == 0 {
            return Err(HookError::Unresolved(id.to_owned()));
        }
        // SAFETY: contract above — caller supplies a live code entry.
        let installed = unsafe { arm64::install(entry.address, destination) }.map_err(
            |error| match error {
                arm64::DetourError::UnsupportedPrologue {
                    instruction,
                    pc_offset,
                } => HookError::UnsupportedPrologue {
                    hook_id: id.to_owned(),
                    instruction,
                    pc_offset,
                },
                other => HookError::Detour {
                    hook_id: id.to_owned(),
                    reason: other.to_string(),
                },
            },
        )?;
        Ok(Detour {
            hook_id: id.to_owned(),
            address: entry.address,
            original: installed.trampoline,
            replacement: destination,
            shape: installed.shape,
            covered_bytes: installed.covered_bytes,
            saved_word: installed.saved_word,
        })
    }

    /// Non-production targets: no inline detour support — explicit failure
    /// instead of a fake success (the pre-51 pointer-slot behavior is gone).
    #[cfg(not(all(target_arch = "aarch64", target_os = "linux")))]
    pub unsafe fn apply_detour(
        &self,
        id: &str,
        destination: usize,
    ) -> Result<Detour, HookError> {
        let entry = self
            .entries
            .get(id)
            .ok_or_else(|| HookError::UnknownHook(id.to_owned()))?;
        if entry.address == 0 {
            return Err(HookError::Unresolved(id.to_owned()));
        }
        let _ = destination;
        Err(HookError::Detour {
            hook_id: id.to_owned(),
            reason: "inline detours require an aarch64 linux target".to_owned(),
        })
    }

    /// Restore the saved prologue over an installed detour (same
    /// execute-preserving patch window). The trampoline page stays mapped:
    /// calling the original keeps working — only the entry stops
    /// redirecting.
    ///
    /// Ticket 82 rework contract: the saved word is an arbitrary prologue
    /// instruction, so no thread may be executing the target entry while it
    /// goes back. The production `Il2cppReady` lifecycle therefore never
    /// restores at runtime (the entry stays redirected; the trampoline keeps
    /// the original callable); this method remains for pre-guest machinery
    /// and tests.
    ///
    /// # Safety
    /// Same contract as [`HookRegistry::apply_detour`], and the target entry
    /// must not be executing during the restore.
    #[cfg(all(target_arch = "aarch64", target_os = "linux"))]
    pub unsafe fn restore_detour(&self, detour: &Detour) -> Result<(), HookError> {
        // SAFETY: the detour was produced by apply_detour over live code.
        let installed = arm64::InstalledDetour {
            target: detour.address,
            destination: detour.replacement,
            trampoline: detour.original,
            shape: detour.shape,
            covered_bytes: detour.covered_bytes,
            saved_word: detour.saved_word,
        };
        // SAFETY: contract as apply_detour.
        unsafe { arm64::restore(&installed) }.map_err(|error| HookError::Detour {
            hook_id: detour.hook_id.clone(),
            reason: error.to_string(),
        })
    }

    /// Non-production targets: nothing was installed, nothing to restore.
    /// The ticket 82 rework contract on the aarch64 variant applies equally:
    /// the production Il2cppReady lifecycle never restores at runtime.
    #[cfg(not(all(target_arch = "aarch64", target_os = "linux")))]
    pub unsafe fn restore_detour(&self, detour: &Detour) -> Result<(), HookError> {
        Err(HookError::Detour {
            hook_id: detour.hook_id.clone(),
            reason: "inline detours require an aarch64 linux target".to_owned(),
        })
    }
}

/// An installed detour record (guest diagnostics keep these for restore).
/// `original` is the trampoline entry — the callable original function
/// (oracle `orig_out` semantics) — not the overwritten bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detour {
    pub hook_id: String,
    /// Patched entry address.
    pub address: usize,
    /// Trampoline that replays the relocated entry word and resumes the
    /// original.
    pub original: usize,
    pub replacement: usize,
    /// Redirect shape chosen by the range check (direct branch to the
    /// destination vs branch to a near absolute veneer).
    pub shape: HookShape,
    /// Entry bytes the redirect overwrote (always 4: one instruction word).
    pub covered_bytes: usize,
    /// The saved entry word, written back by restore.
    pub saved_word: u32,
}

#[derive(Debug)]
pub enum HookError {
    UnknownHook(String),
    Unresolved(String),
    /// The target prologue cannot be relocated; the target was left intact.
    UnsupportedPrologue {
        hook_id: String,
        instruction: u32,
        pc_offset: usize,
    },
    /// Any other install/restore failure (mapping, protection, alignment).
    Detour { hook_id: String, reason: String },
}

impl std::fmt::Display for HookError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HookError::UnknownHook(id) => write!(f, "hook `{id}` is not registered"),
            HookError::Unresolved(id) => write!(
                f,
                "hook `{id}` has no resolved guest address; load the guest il2cpp module first"
            ),
            HookError::UnsupportedPrologue {
                hook_id,
                instruction,
                pc_offset,
            } => write!(
                f,
                "hook `{hook_id}` cannot be detoured: unsupported prologue instruction \
                 {instruction:#010x} at {pc_offset:#x} (target left intact)"
            ),
            HookError::Detour { hook_id, reason } => {
                write!(f, "hook `{hook_id}` detour failed: {reason}")
            }
        }
    }
}

impl std::error::Error for HookError {}

/// Init phase: read the legacy `[[il2cpp_patch]]` table through the Host
/// API v0 getters and report what will be installed — the same surface the
/// reference plugin init uses (`config_array_size` + dotted reads, then a
/// count log). Requests are retained and installed after successful IL2CPP
/// initialization through common's checked managed gateway; init itself does
/// not access managed objects. Absent table logs the reference's
/// "no il2cpp_patch configuration" and succeeds.
///
/// Beyond the config half, init arms the ticket-78 producer: the capability
/// subscribes to the il2cpp module event, detours the guest's `il2cpp_init`
/// export and broadcasts `Il2cppReady` once it returns successfully — the
/// event-model translation of the reference `il2cpp_post_init` broker.
#[no_mangle]
/// # Safety
/// The host table and callbacks remain mapped for the process; guest symbol
/// lookup (including the int-returning il2cpp_init) and module events obey the
/// same-kit native ABI and quiescent hook
/// installation contract.
unsafe extern "C" fn rudroid_plugin_init(api: Option<&'static HostApiV0>) -> c_int {
    let Some(api) = api else {
        return -1;
    };
    if api.abi_version != HOST_API_VERSION {
        return -2;
    }
    let registry = HookRegistry::from_host_api(api);
    configured::configure(registry.patches().to_vec(),api);
    let tag = c"IL2PATCH";
    let log = |message: &str| {
        // NUL rejection preserved (skip, never escape) for this call site.
        if message.contains('\0') {
            return;
        }
        api.log_line(tag, message);
    };
    let configured = registry.configured_patches();
    if configured == 0 {
        log("no il2cpp_patch configuration");
    } else {
        let loaded = registry.patches().len();
        if configured > loaded {
            log(&format!("only the first {loaded} patches can be loaded"));
        }
        log(&format!(
            "patches={loaded} configured={configured} (validated requests; installation follows successful IL2CPP initialization)"
        ));
    }
    arm_il2cpp_ready_producer(api, &log)
}

// ---------------------------------------------------------------------------
// Ticket 78: the Il2cppReady producer. Mapped → detour `il2cpp_init`;
// init returning nonzero success → broadcast `Il2cppReady` once, restore
// the guest entry. The reference analogue is `il2cpp_post_init.cpp`
// (detour `il2cpp_init`, dispatch the post-init callbacks after it returns).
// ---------------------------------------------------------------------------

/// Pinned producer surface (ticket 82): set once at init and never mutated.
/// `HostApiV0` is plain function pointers (auto `Send`/`Sync`), so the hot
/// detour path reads it lock-free — no producer lock can ever be held across
/// the guest call, the broadcast or a subscriber callback.
static PRODUCER_API: std::sync::OnceLock<HostApiV0> = std::sync::OnceLock::new();
/// Trampoline of the installed `il2cpp_init` detour (0 = not installed).
static INIT_ORIG: Original<Il2cppInitFn> = Original::new();
type Il2cppInitFn = unsafe extern "C-unwind" fn(domain_name: *const c_char) -> c_int;
/// One-shot guard: `Il2cppReady` fires at most once per process.
static READY_FIRED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
// Ticket 82 rework: the old READY_DETOUR restore bookkeeping is gone with
// the runtime restore itself — the guest entry stays redirected for the
// process lifetime, so no state has to outlive the install.

/// Poison-tolerant lock (house rule): a subscriber that panicked must not
/// wedge the next bring-up; the guard still hands out the data. The 82
/// rework removed the last production user (READY_DETOUR); the helper
/// stays for the lifecycle tests.
#[cfg(test)]
fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn producer_log(message: &str) {
    let Some(api) = PRODUCER_API.get() else {
        return;
    };
    api.log_line(c"IL2PATCH", message);
}

/// Field-wise copy of the loader table (ticket 80 will collapse the per-cap
/// copies into a common helper; il2cpp_hook keeps one local call site).
fn copy_host_api(api: &HostApiV0) -> HostApiV0 {
    // Value copy of the pinned table (ticket 80): no lifetime is extended.
    *api
}

/// Arm the producer: pin the host copy once, subscribe to the il2cpp module
/// event. A duplicate subscription is the registry's first-write-wins
/// rejection (returns -3 like every other registration failure).
fn arm_il2cpp_ready_producer(api: &HostApiV0, log: &dyn Fn(&str)) -> c_int {
    use std::sync::atomic::{AtomicU8, Ordering};
    const REGISTERING: u8 = 1;
    const MAPPED: u8 = 2;
    const READY: u8 = 3;
    static STAGE: AtomicU8 = AtomicU8::new(0);
    let previous = STAGE.load(Ordering::Acquire);
    if previous == READY { return 0; }
    if previous == REGISTERING || STAGE.compare_exchange(previous, REGISTERING, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return -3;
    }
    PRODUCER_API.get_or_init(|| copy_host_api(api));
    if previous != MAPPED && !api.on_module_loaded(ModuleKind::Il2cpp, on_il2cpp_mapped, std::ptr::null_mut()) {
        STAGE.store(0, Ordering::Release);
        log("module subscription rejected — il2cpp-ready producer not armed");
        return -3;
    }
    if !api.on_module_loaded(ModuleKind::UnityStopping, configured::stopping, std::ptr::null_mut()) {
        STAGE.store(MAPPED, Ordering::Release);
        log("stop subscription rejected — configured hook shutdown unavailable");
        return -3;
    }
    STAGE.store(READY, Ordering::Release);
    log("il2cpp-ready producer armed: waiting for the il2cpp module (ticket 78)");
    0
}

/// Module-loaded callback: bind the il2cpp module, detour its `il2cpp_init`
/// export. A missing export or a failed detour is a structured diagnostic —
/// the load itself never fails from producer machinery (ticket 78
/// constraint 3). No producer lock is held across any of this (ticket 82).
extern "C" fn on_il2cpp_mapped(event: Option<&RudroidModuleEvent>, _user: *mut c_void) {
    let Some(event) = event else {
        return;
    };
    if event.kind != ModuleKind::Il2cpp as u32 {
        return;
    }
    let Some(api) = PRODUCER_API.get() else {
        return;
    };
    let Some(entry) = api.guest_symbol(event.base, c"il2cpp_init") else {
        producer_log(
            "il2cpp_init export missing — Il2cppReady will not fire (metadata-dependent hooks stay off)",
        );
        return;
    };
    static INSTALLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if INSTALLING.swap(true, std::sync::atomic::Ordering::AcqRel) { return; }
    configured::mapped(event.base as usize);
    let mut registry = HookRegistry::default();
    registry.register_request("il2cpp_init", "il2cpp_init");
    if registry.resolve("il2cpp_init", entry).is_err() {
        return;
    }
    // SAFETY: entry is a live guest code page and il2cpp_init has not run
    // yet (the module-event window); the arm64 install keeps execute
    // permission on the page and performs its own cache maintenance.
    match unsafe { registry.apply_detour("il2cpp_init", il2cpp_init_detour as usize) } {
        Ok(detour) => {
            // SAFETY: the trampoline of the il2cpp_init export just detoured
            // with `il2cpp_init_detour`.
            unsafe { INIT_ORIG.set(detour.original) };
            producer_log(
                "il2cpp_init detoured — Il2cppReady will fire once init returns (ticket 78)",
            );
        }
        Err(error) => {
            producer_log(&format!(
                "il2cpp_init detour failed: {error} — Il2cppReady will not fire"
            ));
        }
    }
}

/// The detour body — the process's guest-facing callback.
///
/// Lifecycle (ticket 82 rework): run the original; zero success status broadcasts
/// nothing and keeps the detour installed (the guest may retry init); a
/// nonzero success status broadcasts `Il2cppReady` exactly once and DONE — the
/// entry STAYS REDIRECTED for the process lifetime. The trampoline (replays
/// the saved prologue, jumps back into the original body) stays mapped for
/// the process lifetime (arm64 module contract), so later `il2cpp_init`
/// calls run the original code unchanged, `READY_FIRED` keeps the broadcast
/// one-shot, and NO guest code page is ever re-patched while guest threads
/// run. That was the 2026-09-19 review finding: the previous one-shot
/// restore opened a page-wide RW (execute-removed) window through
/// `mprotect` — a thread executing ANY function on that page faulted mid-
/// window, and a resident trampoline did not fix that window. Guest code
/// pages are now written exactly once, in the pre-guest install window.
///
/// The original and detour use `C-unwind` so guest exceptions can cross
/// this Rust frame. Registry callbacks keep their plain C ABI; they must
/// not unwind. This body uses pinned state and poison-tolerant locks, and
/// every expected failure is a logged diagnostic.
unsafe extern "C-unwind" fn il2cpp_init_detour(domain_name: *const c_char) -> c_int {
    let status = match INIT_ORIG.get() {
        // SAFETY: the trampoline replays the saved prologue and resumes the
        // original function — its real signature applies.
        Some(orig) => unsafe { orig(domain_name) },
        None => 0,
    };
    if status == 0 {
        // Retry semantics: keep the detour installed, stay silent.
        return status;
    }
    if READY_FIRED.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return status;
    }
    // Broadcast without holding any producer lock: subscribers may log,
    // patch guest code or re-enter producer helpers.
    if let Some(api) = PRODUCER_API.get() {
        configured::apply(api);
        api.fire_event(ModuleKind::Il2cppReady);
    }
    // Ticket 82 rework: no runtime restore — the entry keeps its branch to
    // the trampoline (behaviorally transparent, see the lifecycle comment).
    // There is deliberately no code-page write and no mprotect on this path.
    producer_log(
        "il2cpp_init returned — Il2cppReady fired; entry stays redirected (no runtime page rewrite, ticket 82)",
    );
    status
}

#[cfg(test)]
#[path = "../tests/unit/lib.rs"]
mod tests;

#[cfg(test)]
#[path="../tests/unit/layout_config.rs"]
mod layout_config_tests;
