//! INPUT:  validated legacy patch requests, pinned Host API and initialized IL2CPP module
//! OUTPUT:  resolved/installed configuration patches or precise rejection diagnostics
//! POS:    connects config to common's checked native boundary without raw object offsets
use super::{PatchMode, PatchRequest};
use rudroid_common::host_api::HostApiV0;
use rudroid_unity_common::{
    il2cpp::Il2cpp,
    managed_hooks::{self, ManagedHookPlan, PatchSpec},
};
use std::{
    ffi::CString,
    sync::{
        atomic::{AtomicUsize, Ordering},
        OnceLock,
    },
};
static REQUESTS: OnceLock<Vec<PatchRequest>> = OnceLock::new();
static LAYOUT: OnceLock<Option<super::layout_config::LayoutRequest>> = OnceLock::new();
static BASE: AtomicUsize = AtomicUsize::new(0);
pub(super) fn configure(requests: Vec<PatchRequest>, host: &HostApiV0) {
    let _ = REQUESTS.set(requests);
    match super::layout_config::LayoutRequest::read(host) {
        Ok(request) => {
            let _ = LAYOUT.set(request);
        }
        Err(reason) => {
            host.log_error(c"UI", &format!("HUD config rejected: {reason}"));
            let _ = LAYOUT.set(None);
        }
    }
}
pub(super) extern "C" fn stopping(
    _: Option<&rudroid_common::registry::RudroidModuleEvent>,
    _: *mut std::ffi::c_void,
) {
    managed_hooks::stop();
}
pub(super) fn mapped(base: usize) {
    BASE.store(base, Ordering::Release);
}

pub(super) fn apply(host: &HostApiV0) {
    let Some(requests) = REQUESTS.get() else {
        return;
    };
    if rudroid_common::pad::Route::read(host) == rudroid_common::pad::Route::Tck {
        super::tck::arm(host, BASE.load(Ordering::Acquire));
    }
    if requests.is_empty()
        && LAYOUT.get().and_then(Option::as_ref).is_none()
    {
        return;
    }
    let base = BASE.load(Ordering::Acquire);
    if base == 0 {
        return;
    }
    // SAFETY: module event identifies trusted process-pinned IL2CPP code and standard exports.
    let api = match unsafe { Il2cpp::bind(base, host.so_symbol, &[]) } {
        Ok(api) => api,
        Err(missing) => {
            host.log_error(c"IL2PATCH", &format!("config binding failed: {missing:?}"));
            return;
        }
    };
    for request in requests {
        let result: Result<usize, String> = (|| {
            let strings = [
                &request.assembly,
                &request.namespace,
                &request.class,
                &request.method,
            ]
            .map(|s| CString::new(s.as_bytes()));
            let [assembly, namespace, class, method] = strings;
            let (assembly, namespace, class, method) = (
                assembly.map_err(|_| "assembly contains NUL")?,
                namespace.map_err(|_| "namespace contains NUL")?,
                class.map_err(|_| "class contains NUL")?,
                method.map_err(|_| "method contains NUL")?,
            );
            let field_name = request
                .field_name
                .as_deref()
                .map(|s| CString::new(s.as_bytes()).map_err(|_| "field_name contains NUL"))
                .transpose()?;
            let source_field_name = request
                .source_field_name
                .as_deref()
                .map(|s| CString::new(s.as_bytes()).map_err(|_| "src_field_name contains NUL"))
                .transpose()?;
            let fallback_string = request
                .fallback_string
                .as_deref()
                .map(|s| CString::new(s.as_bytes()).map_err(|_| "fallback_string contains NUL"))
                .transpose()?;
            // Map config `arg` to the exact AAPCS64 integer/reference register (skipping fp/HFA
            // params in q0..q7). For `set_hfa` / `force_return` / `trace` / `bypass`, `arg` selects
            // an HFA param or is unused so keep `object_register = 0`.
            let needs_x_reg = matches!(
                request.mode,
                PatchMode::Scale
                    | PatchMode::Freeze
                    | PatchMode::TempOverride
                    | PatchMode::StringFallback
            );
            let object_register = if !needs_x_reg || request.object_argument < 0 {
                0
            } else {
                let target_method = api
                    .exact_image(&request.assembly)
                    .and_then(|img| api.class_from_name(img, &namespace, &class))
                    .and_then(|cls| api.unique_method(cls, &method, request.argument_count as u32))
                    .ok_or("method absent or overload ambiguous")?;
                managed_hooks::resolve_param_x_register(
                    api,
                    target_method,
                    request.object_argument as i32,
                )?
            };
            let field_kind = match request.field_type.as_str() {
                "i32" => managed_hooks::FieldKind::I32,
                "bool" => managed_hooks::FieldKind::Bool,
                "f32" => managed_hooks::FieldKind::F32,
                _ => managed_hooks::FieldKind::Auto,
            };
            let spec = PatchSpec {
                assembly: &assembly,
                namespace: &namespace,
                class: &class,
                method: &method,
                argc: request.argument_count as u32,
                object_register,
                field_offset: usize::try_from(request.field).ok(),
                field_name: field_name.as_deref(),
                source_offset: usize::try_from(request.source_field).ok(),
                source_field_name: source_field_name.as_deref(),
                multiplier: request.multiplier,
                value: request.value,
                expected: request.expected,
                restore_after_call: request.restore_after_call,
                field_kind,
                match_string: request.match_string.as_deref(),
                fallback_string: fallback_string.as_deref(),
                hfa_values: request.hfa_values,
                hfa_param: (request.object_argument >= 0).then_some(request.object_argument as usize),
                label: Some(&request.id),
                mode: match request.mode {
                    PatchMode::Scale => managed_hooks::PatchMode::Scale,
                    PatchMode::Freeze => managed_hooks::PatchMode::Freeze,
                    PatchMode::ForceReturn => managed_hooks::PatchMode::ForceReturn,
                    PatchMode::Trace => managed_hooks::PatchMode::Trace,
                    PatchMode::Bypass => managed_hooks::PatchMode::Bypass,
                    PatchMode::TempOverride => managed_hooks::PatchMode::TempOverride,
                    PatchMode::StringFallback => managed_hooks::PatchMode::StringFallback,
                    PatchMode::SetHfa => managed_hooks::PatchMode::SetHfa,
                },
            };
            let plan = ManagedHookPlan::patch(api, &spec)?;
            // SAFETY: called just after il2cpp_init, before game execution, with its target entries idle.
            // Common validates complete register ABI and pins metadata/host/trampolines for the process.
            unsafe { managed_hooks::install(plan, *host) }
        })();
        match result {
            Ok(slot) => host.log_line(
                c"IL2PATCH",
                &format!("configured patch {} installed slot={slot}", request.id),
            ),
            Err(reason) => host.log_error(
                c"IL2PATCH",
                &format!("configured patch {} rejected: {reason}", request.id),
            ),
        }
    }
    if let Some(layout) = LAYOUT.get().and_then(Option::as_ref) {
        let result = ManagedHookPlan::hud(api, &layout.spec())
            .map_err(str::to_owned)
            .and_then(|plan| {
                // SAFETY: same post-init idle installation window and common-verified complete native signature.
                unsafe { managed_hooks::install(plan, *host) }
            });
        match result {
            Ok(slot) => host.log_line(c"UI", &format!("HUD layout installed slot={slot}")),
            Err(reason) => host.log_error(c"UI", &format!("HUD layout rejected: {reason}")),
        }
    }

}
