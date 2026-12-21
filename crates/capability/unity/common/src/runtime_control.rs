//! INPUT:  HostApiV0 named-service registry and bounded target_fps values
//! OUTPUT:  `RuntimeControlServiceV1` ABI contract (`rudroid.unity.runtime_control.v1`) and safe helpers
//! POS:    allows optional rules/scripts to dynamically adjust Unity host pacing without HostApi ABI bumps
#![deny(unsafe_op_in_unsafe_fn)]

use rudroid_common::host_api::{HostApiV0, ServiceContract};
use std::ffi::{c_int, CStr};

pub const RUNTIME_CONTROL_SERVICE_NAME: &CStr = c"rudroid.unity.runtime_control.v1";
pub const RUNTIME_CONTROL_SERVICE_ABI: u32 = 1;
pub const MAX_DYNAMIC_TARGET_FPS: u32 = 240;

/// Process-pinned dynamic pacing service published by the active Unity EngineProfile.
#[repr(C)]
pub struct RuntimeControlServiceV1 {
    pub abi_version: u32,
    /// Sets target FPS (`0` = uncapped, `1..=240` = capped). Returns 0 on success, negative on out-of-range.
    pub set_target_fps: Option<extern "C" fn(fps: u32) -> c_int>,
    /// Returns the currently active target FPS (`0` = uncapped).
    pub get_target_fps: Option<extern "C" fn() -> u32>,
}

// SAFETY: RuntimeControlServiceV1 is a stable POD registered only by the active
// Unity EngineProfile under RUNTIME_CONTROL_SERVICE_NAME at ABI v1 for process life.
unsafe impl ServiceContract for RuntimeControlServiceV1 {
    const NAME: &'static CStr = RUNTIME_CONTROL_SERVICE_NAME;
    const ABI_VERSION: u32 = RUNTIME_CONTROL_SERVICE_ABI;
}

pub fn set_target_fps(api: &HostApiV0, fps: u32) -> Result<(), &'static str> {
    if fps > MAX_DYNAMIC_TARGET_FPS {
        return Err("target_fps out of range (0..=240)");
    }
    let service = api
        .query_service_typed::<RuntimeControlServiceV1>()
        .ok_or("runtime control service unavailable")?;
    let setter = service
        .set_target_fps
        .ok_or("runtime control set_target_fps unavailable")?;
    if setter(fps) == 0 {
        Ok(())
    } else {
        Err("runtime control rejected target_fps")
    }
}

pub fn get_target_fps(api: &HostApiV0) -> Option<u32> {
    let service = api.query_service_typed::<RuntimeControlServiceV1>()?;
    let getter = service.get_target_fps?;
    Some(getter())
}
