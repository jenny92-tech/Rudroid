//! INPUT:  immutable IL2CPP metadata, exact Unity ABI evidence and quiescent target entries
//! OUTPUT:  validated config patch plans and process-pinned scalar/reference ARM64 detours
//! POS:    centralizes native calls, field access and callback-local GC ownership for configuration patches
#![deny(unsafe_op_in_unsafe_fn)]

use rudroid_common::host_api::HostApiV0;
use crate::il2cpp::{Class, Field, GcHandles, GcRoot, Il2cpp, Method, NumericValue, TYPE_STRING};
use std::ffi::{c_void, CStr, CString};
use std::sync::{
    atomic::{AtomicBool, AtomicPtr, AtomicU64, AtomicUsize, Ordering},
    Mutex,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchMode {
    Scale,
    Freeze,
    ForceReturn,
    Trace,
    Bypass,
    /// Pre-call conditional numeric/bool field write with optional unwind-safe restore.
    TempOverride,
    /// Post-call null-return fallback when a string parameter matches `match_string`.
    StringFallback,
    /// Pre-call override of a 1..=4 float AArch64 HFA parameter (Vector2/3/4, Color, Rect).
    SetHfa,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Auto,
    F32,
    I32,
    Bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallbackPhase {
    Before,
    After,
}

/// Synchronous callback invoked from a checked managed hook while local GC roots are active.
/// Implementations must never retain managed object pointers past return.
pub type ManagedCallbackFn =
    fn(user: usize, api: Il2cpp, phase: CallbackPhase, args: &[u64; 8], result: u64);

/// Field names or legacy numeric offsets are matched against IL2CPP metadata before a plan exists.
pub struct PatchSpec<'a> {
    pub assembly: &'a CStr,
    pub namespace: &'a CStr,
    pub class: &'a CStr,
    pub method: &'a CStr,
    pub argc: u32,
    pub object_register: usize,
    pub field_offset: Option<usize>,
    pub field_name: Option<&'a CStr>,
    pub source_offset: Option<usize>,
    pub source_field_name: Option<&'a CStr>,
    pub multiplier: f64,
    pub value: f64,
    pub expected: Option<f64>,
    pub restore_after_call: bool,
    pub field_kind: FieldKind,
    pub match_string: Option<&'a str>,
    pub fallback_string: Option<&'a CStr>,
    pub hfa_values: Option<([f32; 4], usize)>,
    pub hfa_param: Option<usize>,
    pub label: Option<&'a str>,
    pub mode: PatchMode,
}

/// A native register packet; assembly initializes all bytes and has no stack arguments.
#[repr(C, align(16))]
struct Frame {
    x: [u64; 10],
    q: [u8; 128],
    result_x: [u64; 2],
    result_q: [u8; 64],
}

/// Immutable metadata plus bounded diagnostic accounting. No managed object
/// survives a dispatch; the counter never retains or addresses guest memory.
pub struct ManagedHookPlan {
    api: Il2cpp,
    roots: GcHandles,
    method: Method,
    entry: usize,
    references: [Option<Class>; 8],
    string_registers: [bool; 8],
    /// For each parameter index (0..=5), `Some((first_q_reg, float_count))` when it is an f32 HFA.
    hfa_params: [Option<(usize, usize)>; 6],
    result_reference: bool,
    method_register: usize,
    object_register: usize,
    action: Action,
    // Success/failure evidence is bounded independently for each installed
    // plan. An accidentally frequent HUD hook must not flood synchronous I/O.
    reports: AtomicUsize,
}
enum Action {
    Scale {
        field: Field,
        multiplier: f32,
    },
    Freeze {
        field: Field,
        source: Option<Field>,
        value: NumericValue,
    },
    TempOverride {
        field: Field,
        expected: Option<NumericValue>,
        value: NumericValue,
        restore_after_call: bool,
    },
    StringFallback {
        match_string: Box<str>,
        fallback_string: CString,
    },
    SetHfa {
        first_q: usize,
        count: usize,
        values: [f32; 4],
    },
    ForceReturn {
        integer: u64,
        floating: u64,
    },
    Trace {
        calls: AtomicU64,
        label: Box<str>,
    },
    Bypass,
    Callback {
        func: ManagedCallbackFn,
        user: usize,
        before: bool,
        after: bool,
    },
    Hud(Box<crate::hud_layout::HudLayout>),
    Touch(Box<crate::touch_controls::TouchControls>),
}

/// RAII guard restoring a temporarily overridden field even if the guest method unwinds.
struct RestoreField<'a> {
    plan: &'a ManagedHookPlan,
    object: *mut c_void,
    field: Field,
    previous: NumericValue,
}

impl Drop for RestoreField<'_> {
    fn drop(&mut self) {
        self.plan.write(self.object, self.field, self.previous);
    }
}

fn encode_numeric(kind: i32, raw: f64) -> Result<NumericValue, &'static str> {
    if !raw.is_finite() {
        return Err("non-finite field value");
    }
    match kind {
        2 => {
            if raw != 0.0 && raw != 1.0 {
                return Err("bool field value must be 0 or 1");
            }
            Ok(NumericValue::Bool(raw != 0.0))
        }
        8 => {
            if raw < i32::MIN as f64 || raw > i32::MAX as f64 || raw.fract() != 0.0 {
                return Err("i32 field value out of range");
            }
            Ok(NumericValue::I32(raw as i32))
        }
        12 => {
            let f = raw as f32;
            if !f.is_finite() {
                return Err("f32 field value out of range");
            }
            Ok(NumericValue::F32(f))
        }
        _ => Err("unsupported field primitive type"),
    }
}

fn reference(kind: i32) -> bool {
    matches!(kind, 0x0e | 0x12 | 0x14 | 0x1c | 0x1d)
}
fn scalar(kind: i32) -> bool {
    matches!(kind, 2..=13 | 0x18 | 0x19)
}

fn enum_scalar_kind(api: Il2cpp, ty: crate::il2cpp::Type) -> Option<i32> {
    let class = api.class_from_type(ty)?;
    let base = api.enum_base_type(class)?;
    let kind = api.type_kind(base)?;
    (scalar(kind) && !matches!(kind, 12 | 13)).then_some(kind)
}

/// Returns `Some(n)` (`1..=4`) when `ty` (`IL2CPP_TYPE_VALUETYPE`) is a homogeneous
/// single-precision floating-point aggregate (e.g. Vector2, Vector3, Vector4, Color, Rect).
fn hfa_f32_count(api: Il2cpp, ty: crate::il2cpp::Type, depth: u8) -> Option<usize> {
    if depth >= 4 {
        return None;
    }
    let class = api.class_from_type(ty)?;
    let fields = api.fields(class)?;
    let mut count = 0usize;
    for field in fields {
        if api.field_flags(field)? & 0x10 != 0 {
            continue;
        }
        let fty = api.field_type(field)?;
        if api.type_byref(fty) != Some(false) {
            return None;
        }
        match api.type_kind(fty)? {
            12 => count += 1,
            0x11 => count += hfa_f32_count(api, fty, depth + 1)?,
            _ => return None,
        }
        if count > 4 {
            return None;
        }
    }
    if count == 0 {
        return None;
    }
    if api.has("il2cpp_class_value_size") && api.value_layout(class) != Some((count * 4, 4)) {
        return None;
    }
    Some(count)
}

impl ManagedHookPlan {
    pub fn touch_controls(api: Il2cpp) -> Result<Self, &'static str> {
        let class = api
            .find_class(c"InControl", c"TouchManager")
            .ok_or("InControl.TouchManager unavailable")?;
        let method = api
            .unique_method(class, c"set_controlsEnabled", 1)
            .ok_or("TouchManager setter absent/ambiguous")?;
        if !api.method_signature(method, false, &[(2, false)], 1) {
            return Err("TouchManager setter signature mismatch");
        }
        let mut plan = Self::signature(api, class, method)?;
        plan.action = Action::Touch(Box::new(crate::touch_controls::TouchControls::discover(
            api, plan.roots, class,
        )?));
        Ok(plan)
    }
    pub fn hud(api: Il2cpp, spec: &crate::hud_layout::HudSpec<'_>) -> Result<Self, &'static str> {
        let image = api
            .exact_image(spec.assembly.to_str().map_err(|_| "invalid HUD assembly")?)
            .ok_or("HUD assembly unavailable")?;
        let class = api
            .class_from_name(image, spec.namespace, spec.class)
            .ok_or("HUD class unavailable")?;
        let method = api
            .unique_method(class, spec.method, spec.argc)
            .ok_or("HUD method absent or overload ambiguous")?;
        if api.method_flags(method).is_none_or(|f| f & 0x10 != 0) {
            return Err("HUD method must have an instance receiver");
        }
        let mut plan = Self::signature(api, class, method)?;
        plan.action = Action::Hud(Box::new(crate::hud_layout::HudLayout::discover(
            api, plan.roots, class, spec,
        )?));
        Ok(plan)
    }
    /// Attach a synchronous safe callback to a checked ordinary method (used by optional scripting/diagnostics).
    #[allow(clippy::too_many_arguments)]
    pub fn callback(
        api: Il2cpp,
        assembly: &CStr,
        namespace: &CStr,
        class: &CStr,
        method: &CStr,
        argc: u32,
        func: ManagedCallbackFn,
        user: usize,
        before: bool,
        after: bool,
    ) -> Result<Self, &'static str> {
        if !api.thread_attached() {
            return Err("IL2CPP thread not attached");
        }
        if !before && !after {
            return Err("callback must enable before or after phase");
        }
        let image = api
            .exact_image(assembly.to_str().map_err(|_| "invalid assembly")?)
            .ok_or("assembly unavailable")?;
        let class = api
            .class_from_name(image, namespace, class)
            .ok_or("class unavailable")?;
        let method = api
            .unique_method(class, method, argc)
            .ok_or("method absent or overload ambiguous")?;
        Self::callback_method(api, class, method, func, user, before, after)
    }

    /// Attach a synchronous safe callback to an already-resolved ordinary method (e.g. an overload).
    pub fn callback_method(
        api: Il2cpp,
        class: Class,
        method: Method,
        func: ManagedCallbackFn,
        user: usize,
        before: bool,
        after: bool,
    ) -> Result<Self, &'static str> {
        if !api.thread_attached() {
            return Err("IL2CPP thread not attached");
        }
        if !before && !after {
            return Err("callback must enable before or after phase");
        }
        let mut plan = Self::signature(api, class, method)?;
        plan.action = Action::Callback {
            func,
            user,
            before,
            after,
        };
        Ok(plan)
    }

    pub fn patch(api: Il2cpp, spec: &PatchSpec<'_>) -> Result<Self, &'static str> {
        if !api.thread_attached() {
            return Err("IL2CPP thread not attached");
        }
        let image = api
            .exact_image(spec.assembly.to_str().map_err(|_| "invalid assembly")?)
            .ok_or("assembly unavailable")?;
        let class = api
            .class_from_name(image, spec.namespace, spec.class)
            .ok_or("class unavailable")?;
        let method = api
            .unique_method(class, spec.method, spec.argc)
            .ok_or("method absent or overload ambiguous")?;
        let mut plan = Self::signature(api, class, method)?;
        if spec.object_register >= 8 {
            return Err("object register out of range");
        }
        plan.object_register = spec.object_register;
        let object = plan.references.get(spec.object_register).copied().flatten();
        let resolve_field = |name: Option<&CStr>,
                             offset: Option<usize>,
                             expected_kind: FieldKind,
                             writable: bool|
         -> Result<(Field, i32), &'static str> {
            let class = object.ok_or("selected argument is not a managed reference")?;
            let field = match (name, offset) {
                (Some(field_name), Some(off)) => {
                    let by_name = api
                        .field(class, field_name)
                        .ok_or("field name unavailable")?;
                    if api.field_offset(by_name) != Some(off) {
                        return Err("field name and offset disagree");
                    }
                    by_name
                }
                (Some(field_name), None) => api
                    .field(class, field_name)
                    .ok_or("field name unavailable")?,
                (None, Some(off)) => api
                    .field_at_offset(class, off)
                    .ok_or("offset does not identify a unique metadata field")?,
                (None, None) => return Err("field name or offset absent"),
            };
            let ty = api.field_type(field).ok_or("field type absent")?;
            let actual_kind = api.type_kind(ty).ok_or("field type kind absent")?;
            let kind_ok = match expected_kind {
                FieldKind::Auto => matches!(actual_kind, 2 | 8 | 12),
                FieldKind::Bool => actual_kind == 2,
                FieldKind::I32 => actual_kind == 8,
                FieldKind::F32 => actual_kind == 12,
            };
            if api.type_byref(ty) != Some(false)
                || !kind_ok
                || api
                    .field_flags(field)
                    .is_none_or(|f| f & if writable { 0x70 } else { 0x10 } != 0)
                || !api
                    .field_parent(field)
                    .is_some_and(|parent| api.derives_from(class, parent))
            {
                return Err("field type/staticness/mutability/declaring class mismatch");
            }
            if !api.has("il2cpp_field_get_value")
                || (writable && !api.has("il2cpp_field_set_value"))
            {
                return Err("field access exports unavailable");
            }
            Ok((field, actual_kind))
        };
        plan.action = match spec.mode {
            PatchMode::Scale => {
                if !spec.multiplier.is_finite() || !(spec.multiplier as f32).is_finite() {
                    return Err("invalid scale multiplier");
                }
                let (field, _) = resolve_field(spec.field_name, spec.field_offset, FieldKind::F32, true)?;
                Action::Scale {
                    field,
                    multiplier: spec.multiplier as f32,
                }
            }
            PatchMode::Freeze => {
                let (field, kind) =
                    resolve_field(spec.field_name, spec.field_offset, spec.field_kind, true)?;
                let exact_kind = match kind {
                    2 => FieldKind::Bool,
                    8 => FieldKind::I32,
                    12 => FieldKind::F32,
                    _ => return Err("unsupported freeze field type"),
                };
                let source = if spec.source_field_name.is_some() || spec.source_offset.is_some() {
                    Some(
                        resolve_field(spec.source_field_name, spec.source_offset, exact_kind, false)?
                            .0,
                    )
                } else {
                    None
                };
                let value = encode_numeric(kind, spec.value)?;
                Action::Freeze {
                    field,
                    source,
                    value,
                }
            }
            PatchMode::TempOverride => {
                let (field, kind) =
                    resolve_field(spec.field_name, spec.field_offset, spec.field_kind, true)?;
                let value = encode_numeric(kind, spec.value)?;
                let expected = spec
                    .expected
                    .map(|raw| encode_numeric(kind, raw))
                    .transpose()?;
                Action::TempOverride {
                    field,
                    expected,
                    value,
                    restore_after_call: spec.restore_after_call,
                }
            }
            PatchMode::StringFallback => {
                let match_string = spec
                    .match_string
                    .filter(|s| !s.is_empty())
                    .ok_or("string_fallback requires non-empty match_string")?;
                let fallback_string = spec
                    .fallback_string
                    .filter(|s| !s.to_bytes().is_empty())
                    .ok_or("string_fallback requires non-empty fallback_string")?;
                if !plan.string_registers[spec.object_register] {
                    return Err("selected argument is not a System.String parameter");
                }
                if !plan.result_reference {
                    return Err("string_fallback requires a reference return type");
                }
                if !api.has("il2cpp_string_length")
                    || !api.has("il2cpp_string_chars")
                    || !api.has("il2cpp_string_new")
                {
                    return Err("string exports unavailable");
                }
                Action::StringFallback {
                    match_string: match_string.into(),
                    fallback_string: fallback_string.to_owned(),
                }
            }
            PatchMode::SetHfa => {
                let (values, len) = spec
                    .hfa_values
                    .ok_or("set_hfa requires hfa_values (1..=4 floats)")?;
                if !(1..=4).contains(&len) || values[..len].iter().any(|v| !v.is_finite()) {
                    return Err("set_hfa requires 1..=4 finite f32 values");
                }
                let (first_q, count) = match spec.hfa_param {
                    Some(idx) => plan
                        .hfa_params
                        .get(idx)
                        .copied()
                        .flatten()
                        .ok_or("selected parameter is not an f32 HFA value type")?,
                    None => {
                        let mut matches = plan.hfa_params.iter().filter_map(|p| *p);
                        let first = matches
                            .next()
                            .ok_or("method has no f32 HFA parameter")?;
                        if matches.next().is_some() {
                            return Err("method has multiple HFA parameters; specify `arg`");
                        }
                        first
                    }
                };
                if count != len {
                    return Err("set_hfa value count does not match HFA float lane count");
                }
                Action::SetHfa {
                    first_q,
                    count,
                    values,
                }
            }
            PatchMode::ForceReturn => {
                let kind = api
                    .type_kind(api.method_return_type(method).ok_or("return type absent")?)
                    .ok_or("return kind absent")?;
                let (integer, floating) = encode_return(kind, spec.value)?;
                Action::ForceReturn { integer, floating }
            }
            PatchMode::Trace => {
                let label = spec.label.map(str::to_owned).unwrap_or_else(|| {
                    format!(
                        "{}.{}",
                        spec.class.to_string_lossy(),
                        spec.method.to_string_lossy()
                    )
                });
                Action::Trace {
                    calls: AtomicU64::new(0),
                    label: label.into_boxed_str(),
                }
            }
            PatchMode::Bypass => Action::Bypass,
        };
        Ok(plan)
    }

    fn signature(api: Il2cpp, class: Class, method: Method) -> Result<Self, &'static str> {
        if !api.ordinary_method(method) {
            return Err("generic/shared or unverified method metadata");
        }
        let argc = api
            .method_param_count(method)
            .filter(|n| *n <= 6)
            .ok_or("unsupported method arity")?;
        let static_ = api.method_flags(method).ok_or("method flags absent")? & 0x10 != 0;
        let mut references = [None; 8];
        let mut string_registers = [false; 8];
        let mut hfa_params = [None; 6];
        let mut integer = if static_ {
            0
        } else {
            // In IL2CPP ARM64 ABI, instance methods on C# structs receive an unboxed `T*`
            // stack/interior pointer in `x0` with no `Il2CppObject` header; never root it.
            if api.is_valuetype(class) == Some(true) {
                return Err("instance methods on C# struct/ValueType are unsupported");
            }
            references[0] = Some(class);
            1
        };
        let mut floating = 0;
        for index in 0..argc {
            let ty = api
                .method_param(method, index)
                .ok_or("parameter metadata absent")?;
            let kind = api.type_kind(ty).ok_or("parameter kind absent")?;
            if api.type_byref(ty) != Some(false) {
                return Err("byref parameters are unsupported");
            }
            if matches!(kind, 12 | 13) {
                floating += 1;
            } else if reference(kind) {
                if integer >= 8 {
                    return Err("stack parameters are unsupported");
                }
                references[integer] = Some(
                    api.class_from_type(ty)
                        .ok_or("reference parameter class absent")?,
                );
                if kind == TYPE_STRING {
                    string_registers[integer] = true;
                }
                integer += 1;
            } else if scalar(kind) {
                integer += 1;
            } else if kind == 0x11 {
                if enum_scalar_kind(api, ty).is_some() {
                    integer += 1;
                } else if let Some(lanes) = hfa_f32_count(api, ty, 0) {
                    if floating + lanes > 8 {
                        return Err("stack HFA parameters are unsupported");
                    }
                    hfa_params[index as usize] = Some((floating, lanes));
                    floating += lanes;
                } else {
                    return Err("non-HFA/non-enum value-type parameters are unsupported");
                }
            } else {
                return Err("pointer/generic parameters are unsupported");
            }
        }
        if integer >= 8 || floating > 8 {
            return Err("stack parameters are unsupported");
        }
        let ret = api
            .method_return_type(method)
            .ok_or("return metadata absent")?;
        let kind = api.type_kind(ret).ok_or("return kind absent")?;
        let ret_supported = kind == 1
            || scalar(kind)
            || reference(kind)
            || (kind == 0x11
                && (enum_scalar_kind(api, ret).is_some() || hfa_f32_count(api, ret, 0).is_some()));
        if api.type_byref(ret) != Some(false) || !ret_supported {
            return Err("byref/non-HFA value-type/pointer/generic return is unsupported");
        }
        let app = api
            .find_class(c"UnityEngine", c"Application")
            .ok_or("Application unavailable")?;
        let roots = api.verified_gc_handles(app)?;
        let entry = api.method_entry(method).ok_or("method entry absent")?;
        Ok(Self {
            api,
            roots,
            method,
            entry,
            reports: AtomicUsize::new(0),
            references,
            string_registers,
            hfa_params,
            result_reference: reference(kind),
            method_register: integer,
            object_register: 0,
            action: Action::Bypass,
        })
    }

    /// Address used only to detect conflicting hooks; code access remains private.
    pub fn target(&self) -> usize {
        self.entry
    }

    fn inputs(&self, frame: &mut Frame) -> Result<[Option<GcRoot>; 8], &'static str> {
        if !self.api.thread_attached() {
            return Err("thread detached");
        }
        let metadata = frame.x[self.method_register] as usize;
        if metadata != 0 && metadata != self.method.as_ptr() as usize {
            return Err("shared entry MethodInfo mismatch");
        }
        let mut roots: [Option<GcRoot>; 8] = std::array::from_fn(|_| None);
        for (index, class) in self.references.iter().enumerate() {
            let Some(class) = class else {
                continue;
            };
            let object = frame.x[index] as *mut c_void;
            if object.is_null() {
                continue;
            }
            // SAFETY: exact reference register from the checked native method's live input.
            let root = unsafe { self.roots.root(object) }.ok_or("input root creation failed")?;
            // SAFETY: root retains the receiver during the metadata query.
            let actual = unsafe { self.api.object_class(root.target()) }
                .ok_or("input object class absent")?;
            if !self.api.derives_from(actual, *class) && !self.api.is_assignable_from(*class, actual) {
                return Err("input object class mismatch");
            }
            frame.x[index] = root.target() as u64;
            roots[index] = Some(root);
        }
        for (index, root) in roots.iter().enumerate() {
            if let Some(root) = root {
                frame.x[index] = root.target() as u64;
            }
        }
        Ok(roots)
    }

    fn numeric(&self, object: *mut c_void, field: Field) -> Option<NumericValue> {
        // SAFETY: dispatch supplies only the selected, type-checked callback-local root.
        unsafe { self.api.numeric_field(object, field) }
    }
    fn write(&self, object: *mut c_void, field: Field, value: NumericValue) {
        // SAFETY: metadata plan verified instance type and mutability; dispatch retains owner.
        unsafe { self.api.set_numeric_field(object, field, value) };
    }

    fn run(&self, original: usize, host: &HostApiV0, frame: &mut Frame) {
        if !ACTIVE.load(Ordering::Acquire) && matches!(self.action, Action::Touch(_)) {
            return;
        }
        let inputs = if ACTIVE.load(Ordering::Acquire) {
            self.inputs(frame).ok()
        } else {
            None
        };
        if inputs.is_none() {
            call_original(original, frame);
            return;
        }
        let inputs = inputs.expect("checked input owner");
        let object = || {
            inputs
                .get(self.object_register)
                .and_then(|r| r.as_ref())
                .map_or(std::ptr::null_mut(), GcRoot::target)
        };
        if let Action::Touch(ref controls) = self.action {
            if let Some(owner) = inputs[0].as_ref() {
                match controls.before(owner, frame.x[1] & 0xff != 0) {
                    Ok(true) => {}
                    Ok(false) => return,
                    Err(reason) => {
                        self.report(host, || format!("TouchManager fallback stopped: {reason}"));
                        return;
                    }
                }
            }
        }
        if let Action::Scale { field, multiplier } = self.action {
            if let Some(NumericValue::F32(value)) = self.numeric(object(), field) {
                self.write(object(), field, NumericValue::F32(value * multiplier));
            }
        }
        if let Action::SetHfa {
            first_q,
            count,
            values,
        } = self.action
        {
            for i in 0..count {
                let off = (first_q + i) * 16;
                frame.q[off..off + 4].copy_from_slice(&values[i].to_le_bytes());
            }
        }
        // Keep _restore declared AFTER `inputs` so Drop restores the field while the GcRoot is still live.
        let _restore = if let Action::TempOverride {
            field,
            expected,
            value,
            restore_after_call,
        } = self.action
        {
            let obj = object();
            if !obj.is_null() {
                if let Some(previous) = self.numeric(obj, field) {
                    if expected.is_none_or(|want| previous == want) {
                        self.write(obj, field, value);
                        restore_after_call.then_some(RestoreField {
                            plan: self,
                            object: obj,
                            field,
                            previous,
                        })
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };
        if let Action::Trace { ref calls, ref label } = self.action {
            let count = calls.fetch_add(1, Ordering::Relaxed) + 1;
            if count <= 8 || count.is_power_of_two() {
                host.log_line(c"IL2PATCH", &format!("trace {label}: calls={count}"));
            }
        }
        if let Action::Callback {
            func,
            user,
            before: true,
            ..
        } = self.action
        {
            let args: [u64; 8] = frame.x[..8].try_into().expect("8 arg regs");
            func(user, self.api, CallbackPhase::Before, &args, 0);
        }
        if matches!(self.action, Action::Bypass) {
            frame.result_x = [0; 2];
            frame.result_q = [0; 64];
            return;
        }
        call_original(original, frame);
        // Drop the temporary field restore guard immediately after original returns so post-call
        // code sees the restored value (and unwind still runs Drop automatically).
        drop(_restore);
        // StringFallback: zero-cost fast path when original already returned non-null.
        if frame.result_x[0] == 0 && ACTIVE.load(Ordering::Acquire) {
            if let Action::StringFallback {
                ref match_string,
                ref fallback_string,
            } = self.action
            {
                let arg = object();
                // SAFETY: `arg` is a callback-local rooted System.String parameter on an attached thread.
                if !arg.is_null() && unsafe { self.api.string_eq(arg, match_string) } {
                    // SAFETY: attached thread, allocating a temporary managed string immediately rooted below.
                    if let Some(fallback_obj) = unsafe { self.api.new_string(fallback_string) } {
                        // SAFETY: newly allocated managed string is live on this stack.
                        if let Some(fallback_root) = unsafe { self.roots.root(fallback_obj) } {
                            let target_ptr = fallback_root.target();
                            if !target_ptr.is_null() {
                                // Refresh all other rooted reference registers in case `new_string` triggered GC.
                                for (i, root) in inputs.iter().enumerate() {
                                    if i != self.object_register {
                                        if let Some(r) = root {
                                            frame.x[i] = r.target() as u64;
                                        }
                                    }
                                }
                                let saved = frame.x[self.object_register];
                                frame.x[self.object_register] = target_ptr as u64;
                                call_original(original, frame);
                                frame.x[self.object_register] = saved;
                                if frame.result_x[0] != 0 {
                                    self.report(host, || {
                                        format!(
                                            "string_fallback `{match_string}` -> `{}` resolved",
                                            fallback_string.to_string_lossy()
                                        )
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
        // Root the original reference result before post-hook managed calls can trigger GC.
        let result = if self.result_reference && frame.result_x[0] != 0 {
            // SAFETY: just-returned live managed reference from the checked method ABI.
            unsafe { self.roots.root(frame.result_x[0] as *mut c_void) }
        } else {
            None
        };
        if self.result_reference && frame.result_x[0] != 0 && result.is_none() {
            return;
        }
        if ACTIVE.load(Ordering::Acquire) {
            match self.action {
                Action::Freeze {
                    field,
                    source,
                    value,
                } => {
                    let value = source.map_or(Some(value), |source| self.numeric(object(), source));
                    if let Some(value) = value {
                        self.write(object(), field, value);
                    }
                }
                Action::ForceReturn { integer, floating } => {
                    frame.result_x[0] = integer;
                    frame.result_q[..8].copy_from_slice(&floating.to_le_bytes());
                }
                Action::Callback {
                    func,
                    user,
                    after: true,
                    ..
                } => {
                    let args: [u64; 8] = frame.x[..8].try_into().expect("8 arg regs");
                    let res = result
                        .as_ref()
                        .map_or(frame.result_x[0], |r| r.target() as u64);
                    func(user, self.api, CallbackPhase::After, &args, res);
                }
                Action::Hud(ref layout) => {
                    if let Some(owner) = inputs[0].as_ref() {
                        match layout.apply(owner) {
                            Ok(count) => {
                                self.report(host, || format!("layout applied: hidden={count}"))
                            }
                            Err(reason) => {
                                self.report(host, || format!("layout stopped: {reason}"))
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if !matches!(self.action, Action::ForceReturn { .. }) {
            if let Some(result) = result {
                frame.result_x[0] = result.target() as u64;
            }
        }
    }

    fn report(&self, host: &HostApiV0, message: impl FnOnce() -> String) {
        if self.reports.load(Ordering::Relaxed) >= 3 {
            return;
        }
        if self.reports.fetch_add(1, Ordering::Relaxed) < 3 {
            host.log_line(c"UI", &message());
        }
    }
}

fn encode_return(kind: i32, value: f64) -> Result<(u64, u64), &'static str> {
    if !value.is_finite() {
        return Err("non-finite return value");
    }
    if kind == 12 {
        let f = value as f32;
        if !f.is_finite() {
            return Err("f32 return out of range");
        }
        return Ok((0, f.to_bits() as u64));
    }
    if kind == 13 {
        return Ok((0, value.to_bits()));
    }
    if kind == 1 || reference(kind) {
        return if value == 0.0 {
            Ok((0, 0))
        } else {
            Err("only zero void/null reference return is supported")
        };
    }
    let (min, max) = match kind {
        2 => (0.0, 1.0),
        3 | 7 => (0.0, u16::MAX as f64),
        4 => (i8::MIN as f64, i8::MAX as f64),
        5 => (0.0, u8::MAX as f64),
        6 => (i16::MIN as f64, i16::MAX as f64),
        8 | 0x11 => (i32::MIN as f64, i32::MAX as f64),
        9 => (0.0, u32::MAX as f64),
        10 | 0x18 => (-9223372036854775808.0, 9223372036854775808.0),
        11 | 0x19 => (0.0, 18446744073709551616.0),
        _ => return Err("unsupported scalar return"),
    };
    if value.fract() != 0.0
        || value < min
        || value > max
        || (matches!(kind, 10 | 11 | 0x18 | 0x19) && value == max)
    {
        return Err("integer return out of range or non-integral");
    }
    Ok((
        if min < 0.0 {
            value as i64 as u64
        } else {
            value as u64
        },
        0,
    ))
}

/// Resolve a logical parameter index (`arg < 0` => `x0` / `this`, `arg >= 0` => parameter `arg`)
/// to its exact AAPCS64 integer/reference register index `x0..x7`, accurately skipping `f32`/`f64`/HFA
/// parameters that occupy `q0..q7` instead of `x` registers.
pub fn resolve_param_x_register(api: Il2cpp, method: Method, arg: i32) -> Result<usize, &'static str> {
    if arg < 0 {
        return Ok(0);
    }
    let argc = api
        .method_param_count(method)
        .filter(|n| *n <= 6)
        .ok_or("unsupported method arity")?;
    let target = arg as u32;
    if target >= argc {
        return Err("arg index out of range for method arity");
    }
    let static_ = api.method_flags(method).ok_or("method flags absent")? & 0x10 != 0;
    let mut integer = if static_ { 0usize } else { 1usize };
    for index in 0..=target {
        let ty = api
            .method_param(method, index)
            .ok_or("parameter metadata absent")?;
        let kind = api.type_kind(ty).ok_or("parameter kind absent")?;
        let uses_fp = matches!(kind, 12 | 13)
            || (kind == 0x11 && hfa_f32_count(api, ty, 0).is_some());
        if index == target {
            return if uses_fp {
                Err("selected parameter is passed in floating-point register, not an object/string x register")
            } else if integer >= 8 {
                Err("selected parameter register out of range")
            } else {
                Ok(integer)
            };
        }
        if !uses_fp {
            integer += 1;
        }
    }
    Err("parameter register resolution failed")
}

struct Slot {
    plan: ManagedHookPlan,
    host: HostApiV0,
    original: AtomicUsize,
}
static SLOTS: [AtomicPtr<Slot>; 32] = [const { AtomicPtr::new(std::ptr::null_mut()) }; 32];
static INSTALL: Mutex<()> = Mutex::new(());
static ACTIVE: AtomicBool = AtomicBool::new(true);
pub fn slot_capacity() -> usize {
    SLOTS.len()
}
pub fn installed_count() -> usize {
    SLOTS.iter().filter(|s| !s.load(Ordering::Acquire).is_null()).count()
}
pub(crate) fn active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}
pub fn stop() {
    ACTIVE.store(false, Ordering::Release);
}

/// # Safety
/// The trusted method entry is idle throughout patch/publication; code and host stay mapped.
/// All calls use the exact ordinary method signature checked by this plan.
/// If near-page allocation fails, the ordinary entry must have no alternate interior
/// entry into its first 16 bytes, and all covered instructions stay idle until publication.
pub unsafe fn install(plan: ManagedHookPlan, host: HostApiV0) -> Result<usize, String> {
    let _guard = INSTALL.lock().unwrap_or_else(|e| e.into_inner());
    for slot_cell in &SLOTS {
        let ptr = slot_cell.load(Ordering::Acquire);
        if !ptr.is_null() {
            // SAFETY: published slots are process-pinned and immutable except `original`.
            let existing = unsafe { &*ptr };
            if existing.plan.entry == plan.entry {
                return Err("target already has a configured hook".into());
            }
        }
    }
    let index = SLOTS
        .iter()
        .position(|s| s.load(Ordering::Acquire).is_null())
        .ok_or("configured hook slots exhausted")?;
    let entry = plan.entry;
    let destination = slot_address(index).ok_or("managed gateways require GNU ARM64 Linux")?;

    // Publish slot metadata BEFORE writing the live branch detour so any concurrent thread
    // entering the gateway sees the slot and waits briefly for `original` rather than skipping it.
    let slot_ptr = Box::into_raw(Box::new(Slot {
        plan,
        host,
        original: AtomicUsize::new(0),
    }));
    SLOTS[index].store(slot_ptr, Ordering::Release);

    // SAFETY: checked signature, assembly gateway, process pinning and caller's idle target window.
    let detour_res = unsafe {
        match rudroid_common::arm64_detour::install(entry, destination) {
            Ok(detour) => Ok(detour.trampoline),
            Err(rudroid_common::arm64_detour::DetourError::NoNearTrampoline { .. }) => {
                let page = libc::sysconf(libc::_SC_PAGESIZE);
                if page < 16 || entry % (page as usize) > (page as usize) - 16 {
                    Err(rudroid_common::arm64_detour::DetourError::Protection(
                        "startup redirect would cross an unverified code page".into(),
                    ))
                } else {
                    // SAFETY: the entry's readable executable page contains the whole bounded prefix.
                    let words =
                        std::array::from_fn(|i| (entry as *const u32).add(i).read_volatile());
                    if !startup_prefix(&words) {
                        Err(rudroid_common::arm64_detour::DetourError::Protection(
                            "startup redirect requires four non-terminal entry instructions".into(),
                        ))
                    } else {
                        rudroid_common::arm64_detour::install_quiescent(entry, destination)
                    }
                }
            }
            Err(error) => Err(error),
        }
    };

    match detour_res {
        Ok(original) => {
            // SAFETY: `slot_ptr` is published and process-pinned.
            unsafe { (*slot_ptr).original.store(original, Ordering::Release) };
            Ok(index)
        }
        Err(error) => {
            // Detour was never written, so no thread can enter this gateway slot; reclaim safely.
            SLOTS[index].store(std::ptr::null_mut(), Ordering::Release);
            // SAFETY: `slot_ptr` was allocated by `Box::into_raw` above and is now unreachable.
            unsafe { drop(Box::from_raw(slot_ptr)) };
            Err(error.to_string())
        }
    }
}

fn startup_prefix(words: &[u32; 4]) -> bool {
    words[..3].iter().all(|&word| {
        // Unconditional B and all indirect branches/returns terminate the ordinary method prefix.
        word & 0xfc00_0000 != 0x1400_0000 && word & 0xfe00_0000 != 0xd600_0000
    })
}

#[cfg(all(target_arch = "aarch64", target_os = "linux", target_env = "gnu"))]
macro_rules! gateways {($($name:ident),*)=>{
    extern "C-unwind" {$(fn $name();)* fn rudroid_managed_call_original(address:usize,frame:&mut Frame);}
    fn slot_address(index:usize)->Option<usize>{[$($name as *const () as usize),*].get(index).copied()}
};}
#[cfg(all(target_arch = "aarch64", target_os = "linux", target_env = "gnu"))]
gateways!(
    rudroid_managed_slot_0,
    rudroid_managed_slot_1,
    rudroid_managed_slot_2,
    rudroid_managed_slot_3,
    rudroid_managed_slot_4,
    rudroid_managed_slot_5,
    rudroid_managed_slot_6,
    rudroid_managed_slot_7,
    rudroid_managed_slot_8,
    rudroid_managed_slot_9,
    rudroid_managed_slot_10,
    rudroid_managed_slot_11,
    rudroid_managed_slot_12,
    rudroid_managed_slot_13,
    rudroid_managed_slot_14,
    rudroid_managed_slot_15,
    rudroid_managed_slot_16,
    rudroid_managed_slot_17,
    rudroid_managed_slot_18,
    rudroid_managed_slot_19,
    rudroid_managed_slot_20,
    rudroid_managed_slot_21,
    rudroid_managed_slot_22,
    rudroid_managed_slot_23,
    rudroid_managed_slot_24,
    rudroid_managed_slot_25,
    rudroid_managed_slot_26,
    rudroid_managed_slot_27,
    rudroid_managed_slot_28,
    rudroid_managed_slot_29,
    rudroid_managed_slot_30,
    rudroid_managed_slot_31
);
#[cfg(not(all(target_arch = "aarch64", target_os = "linux", target_env = "gnu")))]
fn slot_address(_: usize) -> Option<usize> {
    None
}

fn call_original(address: usize, frame: &mut Frame) {
    #[cfg(all(target_arch = "aarch64", target_os = "linux", target_env = "gnu"))]
    // SAFETY: private dispatch passes the checked method's trampoline and complete initialized packet;
    // scalar/reference-only, register-fitting metadata forbids stack/aggregate/sret prototypes.
    unsafe {
        rudroid_managed_call_original(address, frame)
    };
    #[cfg(not(all(target_arch = "aarch64", target_os = "linux", target_env = "gnu")))]
    {
        let _ = (address, frame);
    }
}

#[no_mangle]
extern "C-unwind" fn rudroid_managed_dispatch(index: usize, frame: &mut Frame) {
    let Some(cell) = SLOTS.get(index) else {
        return;
    };
    let ptr = cell.load(Ordering::Acquire);
    if ptr.is_null() {
        return;
    }
    // SAFETY: `ptr` is process-pinned once the branch targeting this slot is written.
    let slot = unsafe { &*ptr };
    let mut original = slot.original.load(Ordering::Acquire);
    while original == 0 {
        std::hint::spin_loop();
        original = slot.original.load(Ordering::Acquire);
    }
    slot.plan.run(original, &slot.host, frame);
}

#[cfg(test)]
#[path = "../tests/unit/managed_hooks.rs"]
mod tests;
