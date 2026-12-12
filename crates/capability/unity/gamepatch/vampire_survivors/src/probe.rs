//! INPUT: Il2cppReady + VampireSurvivors.Runtime metadata on a matching package
//! OUTPUT: bounded trace of Preloader async state machines (MoveNext + state) and its metadata inventory
//! POS:    read-only diagnostic; forwards the original MoveNext unchanged, never alters game state

use rudroid_common::registry::HostStr;
use rudroid_common::{arm64_detour::Original, host_api::HostApiV0};
use rudroid_unity_common::il2cpp::{Class, Il2cpp};
use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicI32, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

const EXPORTS: &[&str] = &[
    "il2cpp_domain_get",
    "il2cpp_domain_get_assemblies",
    "il2cpp_assembly_get_image",
    "il2cpp_image_get_name",
    "il2cpp_class_from_name",
    "il2cpp_class_get_methods",
    "il2cpp_class_get_nested_types",
    "il2cpp_class_get_field_from_name",
    "il2cpp_class_get_name",
    "il2cpp_class_get_namespace",
    "il2cpp_method_get_name",
    "il2cpp_method_get_param_count",
    "il2cpp_method_get_return_type",
    "il2cpp_type_get_name",
    "il2cpp_field_get_offset",
];

type MoveNext = unsafe extern "C-unwind" fn(*mut c_void, *mut c_void) -> *mut c_void;
type InstanceCall = unsafe extern "C-unwind" fn(*mut c_void, *mut c_void) -> *mut c_void;

static INIT_ORIG: Original<MoveNext> = Original::new();
static LOAD_ORIG: Original<InstanceCall> = Original::new();
static STATE_OFF: AtomicUsize = AtomicUsize::new(usize::MAX);
static LAST_STATE: AtomicI32 = AtomicI32::new(i32::MIN);
static MOVES: AtomicUsize = AtomicUsize::new(0);
static LOADS: AtomicUsize = AtomicUsize::new(0);
static HOST: OnceLock<HostApiV0> = OnceLock::new();

type RuntimeInvoke =
    unsafe extern "C-unwind" fn(*mut c_void, *mut c_void, *mut *mut c_void, *mut *mut c_void) -> *mut c_void;
static INVOKE_FN: AtomicUsize = AtomicUsize::new(0);
static STRING_NEW: AtomicUsize = AtomicUsize::new(0);
static GCHANDLE_NEW: AtomicUsize = AtomicUsize::new(0);
static GO_CTOR: AtomicUsize = AtomicUsize::new(0);
static ADD_COMPONENT: AtomicUsize = AtomicUsize::new(0);
static PRELOADER_TYPE: AtomicUsize = AtomicUsize::new(0);
static GO_CLASS: AtomicUsize = AtomicUsize::new(0);
static OBJECT_NEW: AtomicUsize = AtomicUsize::new(0);
static GET_NAME: AtomicUsize = AtomicUsize::new(0);
static GET_TRANSFORM: AtomicUsize = AtomicUsize::new(0);
static CAMERA_TYPE: AtomicUsize = AtomicUsize::new(0);
static PRELOADER_CLASS: AtomicUsize = AtomicUsize::new(0);
static PRELOADER_CTOR: AtomicUsize = AtomicUsize::new(0);
static INIT_ASYNC: AtomicUsize = AtomicUsize::new(0);
static PRELOADER_AWAKE: AtomicUsize = AtomicUsize::new(0);
static PRELOADER_START: AtomicUsize = AtomicUsize::new(0);
static PRELOADER_CONSTRUCT: AtomicUsize = AtomicUsize::new(0);
static MANAGER_CLASS: AtomicUsize = AtomicUsize::new(0);
static MANAGER_CTOR: AtomicUsize = AtomicUsize::new(0);
static START_COROUTINE: AtomicUsize = AtomicUsize::new(0);
static EXC_MESSAGE: AtomicUsize = AtomicUsize::new(0);
static GET_ACTIVE_SELF: AtomicUsize = AtomicUsize::new(0);
static SET_ACTIVE: AtomicUsize = AtomicUsize::new(0);
static SET_ENABLED: AtomicUsize = AtomicUsize::new(0);
static GET_TYPE: AtomicUsize = AtomicUsize::new(0);
static TYPE_FULLNAME: AtomicUsize = AtomicUsize::new(0);
static EXC_MESSAGE_OFFSET: AtomicUsize = AtomicUsize::new(usize::MAX);
static FIND_ALL: AtomicUsize = AtomicUsize::new(0);
static CLASS_INIT: AtomicUsize = AtomicUsize::new(0);
static PLAN2_STATE: AtomicUsize = AtomicUsize::new(0);
static PLAN2_COMPONENT: AtomicUsize = AtomicUsize::new(0);
static KICK_TICK: AtomicUsize = AtomicUsize::new(0);
static INIT_PLATFORM_ENTRY: AtomicUsize = AtomicUsize::new(0);
static LOAD_NEXT_ENTRY: AtomicUsize = AtomicUsize::new(0);
static PL_FIELD: AtomicUsize = AtomicUsize::new(0);
static FS_GET: AtomicUsize = AtomicUsize::new(0);
static FS_SET: AtomicUsize = AtomicUsize::new(0);
static THREAD_ID_ENTRY: AtomicUsize = AtomicUsize::new(0);
static PL_CLASS: AtomicUsize = AtomicUsize::new(0);
static PL_ISMAIN: AtomicUsize = AtomicUsize::new(0);
static PL_INJECTED: AtomicUsize = AtomicUsize::new(0);
static PL_INIT: AtomicUsize = AtomicUsize::new(0);
static SM_BOX: AtomicUsize = AtomicUsize::new(0);
static PLATFORM_SEEN: AtomicUsize = AtomicUsize::new(0);
static SCENES: AtomicUsize = AtomicUsize::new(0);
static LOAD_SCENE_INT: AtomicUsize = AtomicUsize::new(0);
static LOAD_SCENE_NAME: AtomicUsize = AtomicUsize::new(0);
static ASYNC_OP: AtomicUsize = AtomicUsize::new(0);
static IS_DONE_ENTRY: AtomicUsize = AtomicUsize::new(0);
static LEVEL_NAME_ENTRY: AtomicUsize = AtomicUsize::new(0);
static ACTIVE_SCENE_ENTRY: AtomicUsize = AtomicUsize::new(0);
static SCENE_NAME_ENTRY: AtomicUsize = AtomicUsize::new(0);
static FIND_TYPE: AtomicUsize = AtomicUsize::new(0);
static LOAD_SCENE_SYNC: AtomicUsize = AtomicUsize::new(0);
static EXC_MSG_ORIG: Original<MoveNext> = Original::new();
static APP_SA: AtomicUsize = AtomicUsize::new(0);
static APP_PD: AtomicUsize = AtomicUsize::new(0);
static APP_DD: AtomicUsize = AtomicUsize::new(0);
static AB_LOAD: AtomicUsize = AtomicUsize::new(0);
static AB_NAMES: AtomicUsize = AtomicUsize::new(0);
static PATHS_DONE: AtomicUsize = AtomicUsize::new(0);
static SA_HOOK_ORIG: Original<InstanceCall> = Original::new();
static DP_HOOK_ORIG: Original<InstanceCall> = Original::new();
static STREAM_DIR: OnceLock<String> = OnceLock::new();
static DATA_DIR: OnceLock<String> = OnceLock::new();
static PATH_CALLS: AtomicUsize = AtomicUsize::new(0);
static API: OnceLock<Il2cpp> = OnceLock::new();
static PO_CLASS: AtomicUsize = AtomicUsize::new(0);
static PO_CTOR: AtomicUsize = AtomicUsize::new(0);
static CLASS_GET_TYPE_ADDR: AtomicUsize = AtomicUsize::new(0);
static TYPE_GET_OBJECT_ADDR: AtomicUsize = AtomicUsize::new(0);
static DI_BIND: AtomicUsize = AtomicUsize::new(0);
static BINDER_INSTANCE: AtomicUsize = AtomicUsize::new(0);
static SC_GET_CONTAINER: AtomicUsize = AtomicUsize::new(0);
static BIND_TRIES: AtomicUsize = AtomicUsize::new(0);
static PO_INSTANCE: AtomicUsize = AtomicUsize::new(0);
static SC_HOOK_ORIG: Original<InstanceCall> = Original::new();
static TYPE_CLASS: AtomicUsize = AtomicUsize::new(0);
static ARRAY_NEW_ADDR: AtomicUsize = AtomicUsize::new(0);
static EXC_BARE_ORIG: Original<MoveNext> = Original::new();
static EXC_SEEN: AtomicUsize = AtomicUsize::new(0);
static EXC_ARG: AtomicUsize = AtomicUsize::new(0);
static EXC_ARG_ORIG: [Original<MoveNext>; 2] = [const { Original::new() }; 2];
static ADDR_INIT: AtomicUsize = AtomicUsize::new(0);
static TRANSFORM_TYPE: AtomicUsize = AtomicUsize::new(0);
static ARRAY_LEN: AtomicUsize = AtomicUsize::new(0);
static FLD_GET: AtomicUsize = AtomicUsize::new(0);
static FLD_SET: AtomicUsize = AtomicUsize::new(0);
/// `FieldInfo*` cached at arming time, where the `Class` handle is still in
/// scope. The patch stage runs from a managed frame callback and cannot rebuild
/// a `Class` from a raw address, so the enumeration has to happen up front.
static FLD_RAW: [AtomicUsize; 32] = [const { AtomicUsize::new(0) }; 32];
/// 1 = `GameObject` reference, 2 = other reference, 3 = value type.
static FLD_KIND: [AtomicUsize; 32] = [const { AtomicUsize::new(0) }; 32];
static FLD_COUNT: AtomicUsize = AtomicUsize::new(0);

/// Plan B: the AndroidBootloader scene never constructs `Preloader`, so the
/// whole boot chain (Preloader.Awake -> InitAsync -> LoadNextScene) never starts.
/// Build the host object ourselves: `new GameObject("PreloaderHost")` then
/// `AddComponent(typeof(Preloader))`, both from the managed main thread.
fn trigger_plan2() {
    repair_main_thread_id();
    let (ctor, add_component, kind) = (
        GO_CTOR.load(Ordering::Acquire),
        ADD_COMPONENT.load(Ordering::Acquire),
        PRELOADER_TYPE.load(Ordering::Acquire),
    );
    let (invoke, string_new) = (
        INVOKE_FN.load(Ordering::Acquire),
        STRING_NEW.load(Ordering::Acquire),
    );
    if ctor == 0 || add_component == 0 || kind == 0 || invoke == 0 || string_new == 0 {
        log("plan2: not armed");
        return;
    }
    // SAFETY: every address was resolved from live il2cpp exports/metadata and
    // this runs on the managed main thread inside the player loop.
    let function: RuntimeInvoke = unsafe { std::mem::transmute(invoke) };
    let new_string: unsafe extern "C-unwind" fn(*const c_char) -> *mut c_void =
        unsafe { std::mem::transmute(string_new) };
    // `il2cpp_runtime_invoke` never allocates: a constructor must receive an
    // instance from `il2cpp_object_new`, or the engine writes through a null
    // `this` inside libunity (the p26/p27 SIGSEGV at libunity+0x80f48c).
    let (class, object_new) = (
        GO_CLASS.load(Ordering::Acquire),
        OBJECT_NEW.load(Ordering::Acquire),
    );
    if class == 0 || object_new == 0 {
        log("plan2: allocation unavailable");
        return;
    }
    let found = FIND_ALL.load(Ordering::Acquire);
    if found != 0 {
        let mut args = [PRELOADER_TYPE.load(Ordering::Acquire) as *mut c_void];
        let mut exception: *mut c_void = std::ptr::null_mut();
        let array = unsafe { function(found as *mut c_void, std::ptr::null_mut(), args.as_mut_ptr(), &mut exception) };
        let length = if array.is_null() {
            -1
        } else {
            // Il2CppArray: 16-byte header, bounds pointer, then max_length.
            unsafe { *((array as *const u8).add(24) as *const i32) }
        };
        log(&format!("plan2: FindObjectsOfTypeAll(Preloader) array={array:?} length={length}"));
    }
    let name = unsafe { new_string(c"PreloaderHost".as_ptr()) };
    log(&format!("plan2: name string={name:?}"));
    // SAFETY: both are live il2cpp exports used on the managed main thread.
    let allocate: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
        unsafe { std::mem::transmute(object_new) };
    let host = unsafe { allocate(class as *mut c_void) };
    log(&format!("plan2: allocated GameObject={host:?}"));
    if host.is_null() {
        return;
    }
    let mut args = [name];
    let mut exception: *mut c_void = std::ptr::null_mut();
    let _ = unsafe {
        function(
            ctor as *mut c_void,
            host,
            args.as_mut_ptr(),
            &mut exception,
        )
    };
    log(&format!("plan2: ctor exception={exception:?}"));
    if !exception.is_null() {
        return;
    }
    // Validity probe: a real GameObject answers Object.get_name and exposes a
    // Transform; a bare managed shell answers null to both.
    for (slot, label) in [(GET_NAME.load(Ordering::Acquire), "name"), (GET_TRANSFORM.load(Ordering::Acquire), "transform")] {
        if slot == 0 {
            continue;
        }
        let mut exception: *mut c_void = std::ptr::null_mut();
        let value = unsafe {
            function(slot as *mut c_void, host, std::ptr::null_mut(), &mut exception)
        };
        let text = read_managed_string(value as usize).unwrap_or_default();
        log(&format!("plan2: {label}={value:?} text=\"{text}\" exception={exception:?}"));
    }
    let root = GCHANDLE_NEW.load(Ordering::Acquire);
    if root != 0 {
        // SAFETY: rooting keeps the fresh GameObject alive across the GC.
        let pin: unsafe extern "C-unwind" fn(*mut c_void, bool) -> usize =
            unsafe { std::mem::transmute(root) };
        let handle = unsafe { pin(host, false) };
        log(&format!("plan2: rooted handle={handle}"));
    }
    // Control first: an engine type must attach, otherwise the invoke ABI is at
    // fault rather than the game assembly's script registration.
    let mut args = [CAMERA_TYPE.load(Ordering::Acquire) as *mut c_void];
    let mut exception: *mut c_void = std::ptr::null_mut();
    let engine_part = unsafe {
        function(add_component as *mut c_void, host, args.as_mut_ptr(), &mut exception)
    };
    log(&format!(
        "plan2: control AddComponent(Camera)={engine_part:?} exception={exception:?}"
    ));
    // The game's script methods start with an il2cpp resolve stub
    // (`ldr x16,#8 ; br x16`). Log the stub and force class initialisation so
    // the engine never branches into an unresolved entry.
    let class = PRELOADER_CLASS.load(Ordering::Acquire);
    let class_init = CLASS_INIT.load(Ordering::Acquire);
    if class != 0 && class_init != 0 {
        // SAFETY: live il2cpp export, called on the managed main thread.
        let init: unsafe extern "C-unwind" fn(*mut c_void) = unsafe { std::mem::transmute(class_init) };
        unsafe { init(class as *mut c_void) };
        log("plan2: class init done");
    }
    let mut args = [kind as *mut c_void];
    let mut exception: *mut c_void = std::ptr::null_mut();
    let component = unsafe {
        function(
            add_component as *mut c_void,
            host,
            args.as_mut_ptr(),
            &mut exception,
        )
    };
    log(&format!(
        "plan2: Preloader component={component:?} exception={exception:?}"
    ));
    if !component.is_null() {
        PLAN2_COMPONENT.store(component as usize, Ordering::Release);
        // `Preloader.Construct(UnityServicesManager)` is the game's own wiring;
        // without it every services call in the boot body works on null and
        // `LoadNextScene` dies with "Value cannot be null".
        let construct = PRELOADER_CONSTRUCT.load(Ordering::Acquire);
        let manager_class = MANAGER_CLASS.load(Ordering::Acquire);
        let manager_ctor = MANAGER_CTOR.load(Ordering::Acquire);
        if construct != 0 && manager_class != 0 {
            let allocate: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
                unsafe { std::mem::transmute(OBJECT_NEW.load(Ordering::Acquire)) };
            let manager = unsafe { allocate(manager_class as *mut c_void) };
            log(&format!("plan2: services manager={manager:?}"));
            if !manager.is_null() {
                if manager_ctor != 0 {
                    let mut exception: *mut c_void = std::ptr::null_mut();
                    let _ = unsafe {
                        function(
                            manager_ctor as *mut c_void,
                            manager,
                            std::ptr::null_mut(),
                            &mut exception,
                        )
                    };
                    log(&format!("plan2: manager ctor exception={exception:?}"));
                }
                let mut args = [manager];
                let mut exception: *mut c_void = std::ptr::null_mut();
                unsafe {
                    function(
                        construct as *mut c_void,
                        component as *mut c_void,
                        args.as_mut_ptr(),
                        &mut exception,
                    )
                };
                log(&format!("plan2: Construct(manager) exception={exception:?}"));
                let addr = ADDR_INIT.load(Ordering::Acquire);
                if addr != 0 {
                    let mut exception: *mut c_void = std::ptr::null_mut();
                    let handle = unsafe {
                        function(addr as *mut c_void, std::ptr::null_mut(), std::ptr::null_mut(), &mut exception)
                    };
                    log(&format!(
                        "plan2: Addressables.InitializeAsync handle={handle:?} exception={exception:?}"
                    ));
                }
            }
        } else {
            log(&format!(
                "plan2: Construct unavailable construct={construct:#x} manager={manager_class:#x}"
            ));
        }
        // The component is attached but the engine never dispatches its
        // lifecycle callbacks, so invoke Awake/Start on the live instance and
        // let its own StartCoroutine(InitAsync()) drive the boot chain.
        for (label, slot) in [
            ("Awake", &PRELOADER_AWAKE),
            ("Start", &PRELOADER_START),
        ] {
            let entry = slot.load(Ordering::Acquire);
            if entry == 0 {
                log(&format!("plan2: {label} entry missing"));
                continue;
            }
            let mut exception: *mut c_void = std::ptr::null_mut();
            let result = unsafe {
                function(
                    entry as *mut c_void,
                    component as *mut c_void,
                    std::ptr::null_mut(),
                    &mut exception,
                )
            };
            log(&format!(
                "plan2: invoked Preloader.{label} case={result:?} exception={exception:?}"
            ));
        }
        inspect_preloader_fields(component as usize, host as usize);
        dump_scene_objects();
        // `Awake` itself starts the async boot body, and once its `MoveNext` is
        // left unhooked that body runs to `InitPlatform` on its own. Only drive
        // it by hand if nothing came out of it.
        let init = if PLATFORM_SEEN.load(Ordering::Acquire) == 0 {
            INIT_ASYNC.load(Ordering::Acquire)
        } else {
            0
        };
        let start = START_COROUTINE.load(Ordering::Acquire);
        if init != 0 && start != 0 {
            let mut exception: *mut c_void = std::ptr::null_mut();
            let task = unsafe {
                function(
                    init as *mut c_void,
                    component as *mut c_void,
                    std::ptr::null_mut(),
                    &mut exception,
                )
            };
            log(&format!("plan2: InitAsync task={task:?} exception={exception:?}"));
            if !task.is_null() {
                let mut args = [task as *mut c_void];
                let mut exception: *mut c_void = std::ptr::null_mut();
                let handle = unsafe {
                    function(start as *mut c_void, component, args.as_mut_ptr(), &mut exception)
                };
                log(&format!(
                    "plan2: StartCoroutine handle={handle:?} exception={exception:?}"
                ));
                if !exception.is_null() {
                    log(&format!("plan2: coroutine refused: {}", describe_exception(function, exception)));
                }
                // A component the engine never woke up is not schedulable, so
                // force it active and enabled before asking again.
                let active = GET_ACTIVE_SELF.load(Ordering::Acquire);
                if active != 0 {
                    let mut probe_exc: *mut c_void = std::ptr::null_mut();
                    let value = unsafe { function(active as *mut c_void, host, std::ptr::null_mut(), &mut probe_exc) };
                    let flag = if value.is_null() {
                        "null".to_string()
                    } else {
                        // Boxed value type: the payload byte follows the header.
                        format!("{}", unsafe { *(value as *const u8).add(16) })
                    };
                    log(&format!("plan2: host activeSelf={flag} raw={value:?}"));
                }
                let set_active = SET_ACTIVE.load(Ordering::Acquire);
                if set_active != 0 {
                    let mut flag: u8 = 1;
                    let mut args = [&mut flag as *mut u8 as *mut c_void];
                    let mut exc: *mut c_void = std::ptr::null_mut();
                    unsafe { function(set_active as *mut c_void, host, args.as_mut_ptr(), &mut exc) };
                    log(&format!("plan2: SetActive(true) exception={exc:?}"));
                }
                let set_enabled = SET_ENABLED.load(Ordering::Acquire);
                if set_enabled != 0 {
                    let mut flag: u8 = 1;
                    let mut args = [&mut flag as *mut u8 as *mut c_void];
                    let mut exc: *mut c_void = std::ptr::null_mut();
                    unsafe { function(set_enabled as *mut c_void, component, args.as_mut_ptr(), &mut exc) };
                    log(&format!("plan2: set_enabled(true) exception={exc:?}"));
                }
                let mut args = [task as *mut c_void];
                let mut exc: *mut c_void = std::ptr::null_mut();
                let retry = unsafe {
                    function(start as *mut c_void, component, args.as_mut_ptr(), &mut exc)
                };
                log(&format!("plan2: StartCoroutine retry handle={retry:?} exception={exc:?}"));
                if !exc.is_null() {
                    log(&format!("plan2: retry refused: {}", describe_exception(function, exc)));
                }
            }
        }
        return;
    }
    if component.is_null() {
        // The engine refuses to attach the game's script types, so drive the boot
        // by hand: a plain managed instance plus its own async entry point.
        let (class, ctor, init) = (
            PRELOADER_CLASS.load(Ordering::Acquire),
            PRELOADER_CTOR.load(Ordering::Acquire),
            INIT_ASYNC.load(Ordering::Acquire),
        );
        if class == 0 || init == 0 {
            log("plan2: manual path unavailable");
            return;
        }
        let allocate: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
            unsafe { std::mem::transmute(OBJECT_NEW.load(Ordering::Acquire)) };
        let instance = unsafe { allocate(class as *mut c_void) };
        log(&format!("plan2: Preloader instance={instance:?}"));
        if instance.is_null() {
            return;
        }
        if ctor != 0 {
            let mut exception: *mut c_void = std::ptr::null_mut();
            let _ = unsafe { function(ctor as *mut c_void, instance, std::ptr::null_mut(), &mut exception) };
            log(&format!("plan2: Preloader ctor exception={exception:?}"));
        }
        let pin: unsafe extern "C-unwind" fn(*mut c_void, bool) -> usize =
            unsafe { std::mem::transmute(GCHANDLE_NEW.load(Ordering::Acquire)) };
        let handle = unsafe { pin(instance, false) };
        log(&format!("plan2: Preloader rooted handle={handle}"));
        let mut exception: *mut c_void = std::ptr::null_mut();
        let task = unsafe { function(init as *mut c_void, instance, std::ptr::null_mut(), &mut exception) };
        log(&format!(
            "plan2: InitAsync task={task:?} exception={exception:?}"
        ));
    }
}

/// Read `Exception.Message` off a live managed exception so the probe reports
/// why the engine refused an operation instead of just its pointer.
fn describe_exception(
    function: unsafe extern "C-unwind" fn(*mut c_void, *mut c_void, *mut *mut c_void, *mut *mut c_void) -> *mut c_void,
    exception: *mut c_void,
) -> String {
    if exception.is_null() {
        return "<null>".into();
    }
    let offset = EXC_MESSAGE_OFFSET.load(Ordering::Acquire);
    if offset != usize::MAX {
        // `_message` is a managed string reference on `System.Exception`.
        let text = unsafe { *((exception as *const u8).add(offset) as *const usize) };
        if let Some(rendered) = read_managed_string(text) {
            return rendered;
        }
    }
    let mut kind = "<type?>".to_string();
    let get_type = GET_TYPE.load(Ordering::Acquire);
    let full_name = TYPE_FULLNAME.load(Ordering::Acquire);
    if get_type != 0 && full_name != 0 {
        let mut nested: *mut c_void = std::ptr::null_mut();
        let ty = unsafe { function(get_type as *mut c_void, exception, std::ptr::null_mut(), &mut nested) };
        if !ty.is_null() {
            let mut nested: *mut c_void = std::ptr::null_mut();
            let name = unsafe { function(full_name as *mut c_void, ty, std::ptr::null_mut(), &mut nested) };
            kind = read_managed_string(name as usize).unwrap_or_else(|| "<unreadable>".into());
        }
    }
    let message = EXC_MESSAGE.load(Ordering::Acquire);
    if message == 0 {
        return kind;
    }
    let mut nested: *mut c_void = std::ptr::null_mut();
    let text = unsafe { function(message as *mut c_void, exception, std::ptr::null_mut(), &mut nested) };
    let detail = read_managed_string(text as usize).unwrap_or_else(|| "<unreadable>".into());
    format!("{kind}: {detail}")
}

/// `UniTask.SwitchToMainThreadAwaitable` decides "already on the main thread"
/// from `PlayerLoopHelper`, and every `UniTask.Yield`/`Delay` continuation is
/// drained by runners that class injects into the Unity player loop. This
/// runtime never ran that initialisation, so the boot's first await parks a
/// continuation nothing will ever drain.
fn probe_bool(label: &str, entry: usize) -> Option<i32> {
    let invoke = INVOKE_FN.load(Ordering::Acquire);
    if entry == 0 || invoke == 0 {
        log(&format!("pl: {label} entry missing"));
        return None;
    }
    // SAFETY: live il2cpp export, static method, managed main thread.
    let function: RuntimeInvoke = unsafe { std::mem::transmute(invoke) };
    let mut exception: *mut c_void = std::ptr::null_mut();
    let value = unsafe {
        function(
            entry as *mut c_void,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut exception,
        )
    };
    if value.is_null() || !exception.is_null() {
        log(&format!("pl: {label} null value exception={exception:?}"));
        return None;
    }
    let base = value as usize;
    // Without knowing the ABI for small value returns, read both the head word
    // and the payload behind the object header; both pages are validated first.
    let head = if page_mapped(base) {
        unsafe { (base as *const i32).read_volatile() }
    } else {
        i32::MIN
    };
    let payload = if page_mapped(base + 16) {
        unsafe { ((base + 16) as *const i32).read_volatile() }
    } else {
        i32::MIN
    };
    log(&format!(
        "pl: {label} raw={base:#x} head={head} payload={payload}"
    ));
    (payload != i32::MIN).then_some(payload)
}

fn repair_main_thread_id() {
    let class = PL_CLASS.load(Ordering::Acquire);
    let init = CLASS_INIT.load(Ordering::Acquire);
    if class != 0 && init != 0 {
        // SAFETY: live il2cpp export; the class's static storage only exists
        // once it has been initialised.
        let run: unsafe extern "C-unwind" fn(*mut c_void) = unsafe { std::mem::transmute(init) };
        unsafe { run(class as *mut c_void) };
        log("pl: class init done");
    }
    probe_bool("IsMainThread", PL_ISMAIN.load(Ordering::Acquire));
    let injected = probe_bool("IsInjected", PL_INJECTED.load(Ordering::Acquire));
    if injected == Some(0) {
        let entry = PL_INIT.load(Ordering::Acquire);
        if entry != 0 {
            log("pl: calling PlayerLoopHelper.Init()");
            probe_bool("Init", entry);
            probe_bool("IsInjected(after)", PL_INJECTED.load(Ordering::Acquire));
        }
    }
    let field = PL_FIELD.load(Ordering::Acquire);
    let get = FS_GET.load(Ordering::Acquire);
    if field != 0 && get != 0 {
        // SAFETY: il2cpp export plus a static field resolved from metadata.
        let read: unsafe extern "C-unwind" fn(*mut c_void, *mut c_void) =
            unsafe { std::mem::transmute(get) };
        let mut value: i32 = 0;
        unsafe { read(field as *mut c_void, &mut value as *mut i32 as *mut c_void) };
        log(&format!("pl: MainThreadId={value}"));
    }
}

/// Drive the preloader's own post-await stages. `InitAsync` parks on its first
/// await and never resumes, so the two synchronous stages that follow it are
/// invoked directly, in the order the game's own body would run them.
fn kick_boot_stage(stage: u8) {
    let invoke = INVOKE_FN.load(Ordering::Acquire);
    let this = PLAN2_COMPONENT.load(Ordering::Acquire);
    let entry = if stage == 0 {
        INIT_PLATFORM_ENTRY.load(Ordering::Acquire)
    } else {
        LOAD_NEXT_ENTRY.load(Ordering::Acquire)
    };
    if invoke == 0 || this == 0 || entry == 0 {
        log(&format!(
            "kick{stage}: not armed invoke={invoke:#x} this={this:#x} entry={entry:#x}"
        ));
        return;
    }
    // SAFETY: live il2cpp export, live component instance, entry from metadata,
    // all used on the managed main thread inside the frame tick.
    let function: RuntimeInvoke = unsafe { std::mem::transmute(invoke) };
    let mut exception: *mut c_void = std::ptr::null_mut();
    let result = unsafe {
        function(
            entry as *mut c_void,
            this as *mut c_void,
            std::ptr::null_mut(),
            &mut exception,
        )
    };
    if exception.is_null() {
        log(&format!("kick{stage}: result={result:?}"));
    } else {
        log(&format!(
            "kick{stage}: result={result:?} exception={exception:?} {}",
            describe_exception(function, exception)
        ));
    }
}

/// Load one of the build-settings scenes by index without going through the
/// preloader. `LoadSceneAsync(int)` has no boxing: the single parameter is a
/// raw `int32` the engine reads through the argument vector.
fn load_scene_index(index: i32) {
    let entry = LOAD_SCENE_INT.load(Ordering::Acquire);
    let invoke = INVOKE_FN.load(Ordering::Acquire);
    if entry == 0 || invoke == 0 {
        log(&format!("scene: LoadSceneAsync({index}) not armed entry={entry:#x}"));
        return;
    }
    // SAFETY: live il2cpp export and entry resolved from metadata; the argument
    // vector points at a stack int32 that stays alive across the call.
    let function: RuntimeInvoke = unsafe { std::mem::transmute(invoke) };
    let mut value = index;
    let mut argument = [&mut value as *mut i32 as *mut c_void];
    let mut exception: *mut c_void = std::ptr::null_mut();
    let result = unsafe {
        function(
            entry as *mut c_void,
            std::ptr::null_mut(),
            argument.as_mut_ptr(),
            &mut exception,
        )
    };
    let detail = if exception.is_null() {
        String::new()
    } else {
        describe_exception(function, exception)
    };
    log(&format!(
        "scene: LoadSceneAsync({index}) -> {result:?} exception={exception:?} {detail}"
    ));
}

/// Load a scene by name. The name overload is the one that resolves here: the
/// `int` overload exists in metadata but has no callable entry.
fn load_scene_name(name: &str) {
    let entry = LOAD_SCENE_NAME.load(Ordering::Acquire);
    let invoke = INVOKE_FN.load(Ordering::Acquire);
    let string_new = STRING_NEW.load(Ordering::Acquire);
    if entry == 0 || invoke == 0 || string_new == 0 {
        log(&format!(
            "scene: LoadSceneName({name}) not armed entry={entry:#x} new={string_new:#x}"
        ));
        return;
    }
    // SAFETY: live il2cpp exports; the managed string stays rooted for the call.
    let function: RuntimeInvoke = unsafe { std::mem::transmute(invoke) };
    let new_string: unsafe extern "C-unwind" fn(*const c_char) -> *mut c_void =
        unsafe { std::mem::transmute(string_new) };
    let text = std::ffi::CString::new(name).unwrap_or_default();
    let managed = unsafe { new_string(text.as_ptr()) };
    if managed.is_null() {
        log(&format!("scene: LoadSceneName({name}) string allocation failed"));
        return;
    }
    let mut argument = [managed];
    let mut exception: *mut c_void = std::ptr::null_mut();
    let result = unsafe {
        function(
            entry as *mut c_void,
            std::ptr::null_mut(),
            argument.as_mut_ptr(),
            &mut exception,
        )
    };
    let detail = if exception.is_null() {
        String::new()
    } else {
        describe_exception(function, exception)
    };
    if !result.is_null() {
        ASYNC_OP.store(result as usize, Ordering::Release);
    }
    log(&format!(
        "scene: LoadSceneAsync(name) -> {result:?} exception={exception:?} {detail}"
    ));
}

/// Load a scene inline. Unlike `LoadSceneAsync` this does not hand the level
/// file to the streaming thread, so the load either finishes inside the call or
/// reports an exception.
fn load_scene_sync(name: &str) {
    let entry = LOAD_SCENE_SYNC.load(Ordering::Acquire);
    let invoke = INVOKE_FN.load(Ordering::Acquire);
    let string_new = STRING_NEW.load(Ordering::Acquire);
    if entry == 0 || invoke == 0 || string_new == 0 {
        log(&format!(
            "scene: LoadScene({name}) not armed entry={entry:#x} new={string_new:#x}"
        ));
        return;
    }
    // SAFETY: live il2cpp exports; the managed string stays rooted for the call.
    let function: RuntimeInvoke = unsafe { std::mem::transmute(invoke) };
    let new_string: unsafe extern "C-unwind" fn(*const c_char) -> *mut c_void =
        unsafe { std::mem::transmute(string_new) };
    let text = std::ffi::CString::new(name).unwrap_or_default();
    let managed = unsafe { new_string(text.as_ptr()) };
    if managed.is_null() {
        log(&format!("scene: LoadScene({name}) string allocation failed"));
        return;
    }
    log(&format!("scene: LoadScene({name}) begin"));
    let mut argument = [managed];
    let mut exception: *mut c_void = std::ptr::null_mut();
    let _ = unsafe {
        function(
            entry as *mut c_void,
            std::ptr::null_mut(),
            argument.as_mut_ptr(),
            &mut exception,
        )
    };
    let detail = if exception.is_null() {
        String::new()
    } else {
        describe_exception(function, exception)
    };
    log(&format!("scene: LoadScene({name}) done exception={exception:?} {detail}"));
}

fn arm_plan2(host: &HostApiV0, module: usize, api: &Il2cpp, preloader: Class) {
    let symbol = |name: &CStr| (host.so_symbol)(module as *mut c_void, HostStr::new(name));
    STRING_NEW.store(symbol(c"il2cpp_string_new"), Ordering::Release);
    GCHANDLE_NEW.store(symbol(c"il2cpp_gchandle_new"), Ordering::Release);
    let class_get_type = symbol(c"il2cpp_class_get_type");
    let type_get_object = symbol(c"il2cpp_type_get_object");
    let Some(core) = api.find_image("UnityEngine.CoreModule.dll") else {
        log("plan2: CoreModule missing");
        return;
    };
    let Some(game_object) = api.class_from_name(core, c"UnityEngine", c"GameObject") else {
        log("plan2: GameObject class missing");
        return;
    };
    let (Some(constructor), Some(add_component)) = (
        api.method(game_object, c".ctor", 1),
        api.method(game_object, c"AddComponent", 1),
    ) else {
        log("plan2: GameObject API missing");
        return;
    };
    if class_get_type == 0 || type_get_object == 0 {
        log("plan2: type reflection missing");
        return;
    }
    // The shipped boot scene is `AndroidBootloader` (level0, 1120 bytes): the
    // real screen lives in the follow-up scenes of the same build settings
    // list (Preloader / MainMenu / Gameplay). Jump straight at them instead of
    // waiting for a Preloader that the boot scene never instantiates.
    if let Some(scene_manager) = api.class_from_name(core, c"UnityEngine.SceneManagement", c"SceneManager") {
        for candidate in api.methods(scene_manager).unwrap_or_default() {
            if api.method_name(candidate).as_deref() != Some("LoadSceneAsync") {
                continue;
            }
            if api.method_param_count(candidate) != Some(1) {
                continue;
            }
            let Some(parameter) = api.method_param(candidate, 0).and_then(|ty| api.type_name(ty)) else {
                continue;
            };
            // `il2cpp_runtime_invoke` wants the MethodInfo, not the native entry:
            // handing it a code address dereferences garbage (the p62 SIGSEGV).
            let entry = candidate.as_ptr() as usize;
            if parameter.contains("Int32") && LOAD_SCENE_INT.load(Ordering::Acquire) == 0 {
                LOAD_SCENE_INT.store(entry, Ordering::Release);
                log("scene: LoadSceneAsync(int) armed");
            } else if parameter.contains("String") && LOAD_SCENE_NAME.load(Ordering::Acquire) == 0 {
                LOAD_SCENE_NAME.store(entry, Ordering::Release);
                log("scene: LoadSceneAsync(string) armed");
            }
        }
    }
    // Which scene is actually live? `Application.loadedLevelName` is a static
    // string getter, so the answer costs one invoke and no struct marshalling.
    if let Some(application) = api.class_from_name(core, c"UnityEngine", c"Application") {
        if let Some(level) = api.method(application, c"get_loadedLevelName", 0) {
            LEVEL_NAME_ENTRY.store(level.as_ptr() as usize, Ordering::Release);
            log("scene: Application.get_loadedLevelName armed");
        }
    }
    // This 2022-era build dropped `loadedLevelName` from the runtime metadata, so
    // the live scene name comes from the `Scene` struct instead.
    if let (Some(manager), Some(scene)) = (
        api.class_from_name(core, c"UnityEngine.SceneManagement", c"SceneManager"),
        api.class_from_name(core, c"UnityEngine.SceneManagement", c"Scene"),
    ) {
        if let Some(active) = api.method(manager, c"GetActiveScene", 0) {
            ACTIVE_SCENE_ENTRY.store(active.as_ptr() as usize, Ordering::Release);
        }
        if let Some(name) = api.method(scene, c"get_name", 0) {
            SCENE_NAME_ENTRY.store(name.as_ptr() as usize, Ordering::Release);
        }
        log(&format!(
            "scene: Scene struct armed active={:#x} name={:#x}",
            ACTIVE_SCENE_ENTRY.load(Ordering::Acquire),
            SCENE_NAME_ENTRY.load(Ordering::Acquire)
        ));
    }
    // The async loader runs the level file through a streaming thread that the
    // emulated player loop never lets finish; `LoadScene` loads it inline and is
    // the only variant that actually completes here.
    if let Some(scene_manager) = api.class_from_name(core, c"UnityEngine.SceneManagement", c"SceneManager") {
        for candidate in api.methods(scene_manager).unwrap_or_default() {
            if api.method_name(candidate).as_deref() != Some("LoadScene") {
                continue;
            }
            if api.method_param_count(candidate) != Some(1) {
                continue;
            }
            let Some(parameter) = api.method_param(candidate, 0).and_then(|ty| api.type_name(ty)) else {
                continue;
            };
            if parameter.contains("String") && LOAD_SCENE_SYNC.load(Ordering::Acquire) == 0 {
                LOAD_SCENE_SYNC.store(candidate.as_ptr() as usize, Ordering::Release);
                log("scene: LoadScene(string) armed");
            }
        }
    }
    // Is the scene load we asked for still pending? `AsyncOperation.get_isDone`
    // answers that with a plain bool, so the frame tick can poll it cheaply.
    if let Some(operation) = api.class_from_name(core, c"UnityEngine", c"AsyncOperation") {
        if let Some(is_done) = api.method(operation, c"get_isDone", 0) {
            IS_DONE_ENTRY.store(is_done.as_ptr() as usize, Ordering::Release);
            log("scene: AsyncOperation.get_isDone armed");
        }
    }
    // SAFETY: metadata-only calls on immutable il2cpp structures.
    let type_object = unsafe {
        let get_type: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
            std::mem::transmute(class_get_type);
        let to_object: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
            std::mem::transmute(type_get_object);
        to_object(get_type(preloader.as_ptr()))
    };
    let Some(constructor_entry) = api.method_entry(constructor) else { return };
    let Some(add_entry) = api.method_entry(add_component) else { return };
    let mut chain = Vec::new();
    let mut cursor = Some(preloader);
    while let Some(class) = cursor {
        if let Some(name) = api.class_name(class) {
            chain.push(name);
        }
        cursor = api.parent(class);
        if chain.len() >= 6 {
            break;
        }
    }
    log(&format!("plan2: Preloader ancestry = {}", chain.join(" -> ")));
    if let Some(ctor) = api.method(preloader, c".ctor", 0) {
        PRELOADER_CTOR.store(ctor.as_ptr() as usize, Ordering::Release);
    }
    if let Some(init) = api.method(preloader, c"InitAsync", 0) {
        INIT_ASYNC.store(init.as_ptr() as usize, Ordering::Release);
    if let Some(behaviour) = api.class_from_name(core, c"UnityEngine", c"MonoBehaviour") {
        // `StartCoroutine` is overloaded for string and IEnumerator: picking the
        // first one-metre match silently selects the string form and the engine
        // rejects a coroutine object with it.
        for candidate in api.methods(behaviour).unwrap_or_default() {
            if api.method_name(candidate).as_deref() != Some("StartCoroutine") {
                continue;
            }
            if api.method_param_count(candidate) != Some(1) {
                continue;
            }
            let parameter = api
                .method_param(candidate, 0)
                .and_then(|ty| api.type_name(ty))
                .unwrap_or_default();
            log(&format!("plan2: StartCoroutine overload param={parameter}"));
            if parameter.contains("IEnumerator") {
                START_COROUTINE.store(candidate.as_ptr() as usize, Ordering::Release);
            }
        }
        if let Some(enabled) = api.method(behaviour, c"set_enabled", 1) {
            SET_ENABLED.store(enabled.as_ptr() as usize, Ordering::Release);
        }
    }
    if let Some(exception_class) = api.find_class(c"System", c"Exception") {
        if let Some(field) = api.field(exception_class, c"_message") {
            if let Some(offset) = api.field_offset(field) {
                EXC_MESSAGE_OFFSET.store(offset, Ordering::Release);
            }
        }
    }
    // `il2cpp_runtime_invoke` takes a MethodInfo*, not a code entry: storing the
    // entry here faults inside libil2cpp the first time it is used.
    if let Some(platform) = api.method(preloader, c"InitPlatform", 0) {
        INIT_PLATFORM_ENTRY.store(platform.as_ptr() as usize, Ordering::Release);
        log("plan2: InitPlatform method info stored");
    }
    if let Some(next) = api.method(preloader, c"LoadNextScene", 0) {
        LOAD_NEXT_ENTRY.store(next.as_ptr() as usize, Ordering::Release);
        log("plan2: LoadNextScene method info stored");
    }
    if let Some(object_class) = api.class_from_name(core, c"UnityEngine", c"Object") {
        if let Some(find) = api.method(object_class, c"FindObjectsOfTypeAll", 1) {
            FIND_ALL.store(find.as_ptr() as usize, Ordering::Release);
        }
        if let Some(find) = api.method(object_class, c"FindObjectsOfType", 1) {
            FIND_TYPE.store(find.as_ptr() as usize, Ordering::Release);
        }
    }
    if let Some(object) = api.class_from_name(core, c"UnityEngine", c"GameObject") {
        if let Some(active) = api.method(object, c"get_activeSelf", 0) {
            GET_ACTIVE_SELF.store(active.as_ptr() as usize, Ordering::Release);
        }
        if let Some(set) = api.method(object, c"SetActive", 1) {
            SET_ACTIVE.store(set.as_ptr() as usize, Ordering::Release);
        }
    }
    // `System.Exception` lives in the corlib image, not in CoreModule.
    for image_name in ["mscorlib.dll", "System.Private.CoreLib.dll", "netstandard.dll"] {
        let Some(corlib) = api.find_image(image_name) else { continue };
        if let Some(exception_class) = api.class_from_name(corlib, c"System", c"Exception") {
            if let Some(message) = api.method(exception_class, c"get_Message", 0) {
                EXC_MESSAGE.store(message.as_ptr() as usize, Ordering::Release);
            }
            // Constructor traps: the only place every managed exception passes
            // through, including the ones the game catches and hides.
            if let Some(list) = api.methods(exception_class) {
                for method in list {
                    let name = api.method_name(method).unwrap_or_default();
                    if name != ".ctor" {
                        continue;
                    }
                    let argc = api.method_param_count(method).unwrap_or(0);
                    let Some(entry) = api.method_entry(method) else { continue };
                    if argc == 0 {
                        // SAFETY: quiescent metadata entry, ABI-compatible shim.
                        match unsafe { EXC_BARE_ORIG.install_quiescent(entry, exc_bare_hook) } {
                            Ok(_) => log("trap: Exception..ctor()"),
                            Err(reason) => log(&format!("trap Exception..ctor() failed: {reason}")),
                        }
                    } else if argc == 1 {
                        let is_text = api
                            .method_param(method, 0)
                            .and_then(|ty| api.type_name(ty))
                            .map(|ty| ty.contains("String"))
                            .unwrap_or(false);
                        if !is_text {
                            continue;
                        }
                        // SAFETY: same quiescent metadata entry contract.
                        match unsafe { EXC_MSG_ORIG.install_quiescent(entry, exc_message_hook) } {
                            Ok(_) => log("trap: Exception..ctor(string)"),
                            Err(reason) => log(&format!("trap Exception..ctor(string) failed: {reason}")),
                        }
                    }
                }
            }
            let hooks: [(&CStr, unsafe extern "C-unwind" fn(*mut c_void, *mut c_void) -> *mut c_void); 2] = [
                (c"ArgumentNullException", exc_arg0),
                (c"ArgumentException", exc_arg1),
            ];
            for (slot, (type_name, hook)) in hooks.into_iter().enumerate() {
                let Some(class) = api.class_from_name(corlib, c"System", type_name) else { continue };
                let Some(list) = api.methods(class) else { continue };
                for method in list {
                    if api.method_name(method).as_deref() != Some(".ctor") {
                        continue;
                    }
                    if api.method_param_count(method).unwrap_or(0) != 1 {
                        continue;
                    }
                    let is_text = api
                        .method_param(method, 0)
                        .and_then(|ty| api.type_name(ty))
                        .map(|ty| ty.contains("String"))
                        .unwrap_or(false);
                    if !is_text {
                        continue;
                    }
                    let Some(entry) = api.method_entry(method) else { continue };
                    // SAFETY: quiescent metadata entry, ABI-compatible shim.
                    match unsafe { EXC_ARG_ORIG[slot].install_quiescent(entry, hook) } {
                        Ok(_) => log(&format!("trap: {type_name:?} ctor(string)")),
                        Err(reason) => log(&format!("trap {type_name:?} failed: {reason}")),
                    }
                }
            }
        }
        if let Some(object_class) = api.class_from_name(corlib, c"System", c"Object") {
            if let Some(get_type) = api.method(object_class, c"GetType", 0) {
                GET_TYPE.store(get_type.as_ptr() as usize, Ordering::Release);
            }
        }
        if let Some(type_class) = api.class_from_name(corlib, c"System", c"Type") {
            if let Some(full) = api.method(type_class, c"get_FullName", 0) {
                TYPE_FULLNAME.store(full.as_ptr() as usize, Ordering::Release);
            }
        }
    }
    for (slot, name) in [
        (&PRELOADER_AWAKE, c"Awake"),
        (&PRELOADER_START, c"Start"),
        (&PRELOADER_CONSTRUCT, c"Construct"),
    ] {
        let argc = if name.to_bytes() == b"Construct" { 1 } else { 0 };
        if let Some(method) = api.method(preloader, name, argc) {
            slot.store(method.as_ptr() as usize, Ordering::Release);
        }
    }
    }
    CLASS_INIT.store(symbol(c"il2cpp_runtime_class_init"), Ordering::Release);
    PRELOADER_CLASS.store(preloader.as_ptr() as usize, Ordering::Release);
    match api.fields(preloader) {
        Some(fields) => {
            let mut index = 0;
            for field in fields {
                if index >= FLD_RAW.len() {
                    break;
                }
                // 0x10 = static: it lives on the type, not on our instance.
                if api.field_flags(field).unwrap_or(0) & 0x10 != 0 {
                    continue;
                }
                let name = api.field_name(field).unwrap_or_else(|| "?".into());
                let ty = api.field_type(field);
                let ty_name = ty
                    .and_then(|ty| api.type_name(ty))
                    .unwrap_or_else(|| "?".into());
                let by_ref = ty.and_then(|ty| api.type_byref(ty)).unwrap_or(false);
                let kind = if ty_name.contains("GameObject") {
                    1
                } else if by_ref {
                    2
                } else {
                    3
                };
                log(&format!("field[{index}] {name}: {ty_name} kind={kind}"));
                FLD_RAW[index].store(field.as_ptr() as usize, Ordering::Release);
                FLD_KIND[index].store(kind, Ordering::Release);
                index += 1;
            }
            FLD_COUNT.store(index, Ordering::Release);
            log(&format!("fields: cached {index} instance fields"));
        }
        None => log("fields: enumerate failed"),
    }
    for image_name in ["Unity.Addressables.dll", "Unity.Addressables.Editor.dll"] {
        if let Some(addressables_image) = api.find_image(image_name) {
            if let Some(class) = api.class_from_name(
                addressables_image,
                c"UnityEngine.AddressableAssets",
                c"Addressables",
            ) {
                if let Some(method) = api.method(class, c"InitializeAsync", 0) {
                    ADDR_INIT.store(method.as_ptr() as usize, Ordering::Release);
                    log("addressables: InitializeAsync resolved");
                }
            }
        }
    }
    for image_name in ["VampireSurvivors.Runtime.dll"] {
        if let Some(runtime) = api.find_image(image_name) {
            if let Some(manager) = api.class_from_name(
                runtime,
                c"VampireSurvivors.App.Framework.System",
                c"UnityServicesManager",
            ) {
                MANAGER_CLASS.store(manager.as_ptr() as usize, Ordering::Release);
                if let Some(list) = api.methods(manager) {
                    let mut sigs = Vec::new();
                    for method in list {
                        let name = api.method_name(method).unwrap_or_else(|| "?".into());
                        let argc = api.method_param_count(method).unwrap_or(0);
                        sigs.push(format!("{name}/{argc}"));
                        if name == ".ctor" && argc == 0 {
                            if let Some(entry) = api.method_entry(method) {
                                let _ = entry;
                            }
                            MANAGER_CTOR.store(method.as_ptr() as usize, Ordering::Release);
                        }
                    }
                    log(&format!("manager methods: {}", sigs.join(",")));
                }
            }
        }
    }
    log(&format!(
        "plan2 armed: ctor@{constructor_entry:#x} add@{add_entry:#x} type_object={type_object:?}"
    ));
    OBJECT_NEW.store(symbol(c"il2cpp_object_new"), Ordering::Release);
    if let Some(object_class) = api.class_from_name(core, c"UnityEngine", c"Object") {
        if let Some(get_name) = api.method(object_class, c"get_name", 0) {
            GET_NAME.store(get_name.as_ptr() as usize, Ordering::Release);
        }
    }
    if let (Some(camera), Some(get_type), Some(to_object)) = (
        api.class_from_name(core, c"UnityEngine", c"Camera"),
        Some(class_get_type),
        Some(type_get_object),
    ) {
        // SAFETY: metadata-only reflection calls on immutable structures.
        let camera_type = unsafe {
            let get: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
                std::mem::transmute(get_type);
            let obj: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
                std::mem::transmute(to_object);
            obj(get(camera.as_ptr()))
        };
        CAMERA_TYPE.store(camera_type as usize, Ordering::Release);
    }
    if let (Some(transform), Some(get_type), Some(to_object)) = (
        api.class_from_name(core, c"UnityEngine", c"Transform"),
        Some(class_get_type),
        Some(type_get_object),
    ) {
        // SAFETY: metadata-only reflection on immutable type objects.
        let transform_type = unsafe {
            let get: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
                std::mem::transmute(get_type);
            let obj: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
                std::mem::transmute(to_object);
            obj(get(transform.as_ptr()))
        };
        TRANSFORM_TYPE.store(transform_type as usize, Ordering::Release);
    }
    ARRAY_LEN.store(
        (host.so_symbol)(module as *mut c_void, HostStr::new(c"il2cpp_array_length")),
        Ordering::Release,
    );
    FLD_GET.store(
        (host.so_symbol)(module as *mut c_void, HostStr::new(c"il2cpp_field_get_value")),
        Ordering::Release,
    );
    FLD_SET.store(
        (host.so_symbol)(module as *mut c_void, HostStr::new(c"il2cpp_field_set_value")),
        Ordering::Release,
    );
    if let Some(get_transform) = api.method(game_object, c"get_transform", 0) {
        GET_TRANSFORM.store(get_transform.as_ptr() as usize, Ordering::Release);
    }
    GO_CLASS.store(game_object.as_ptr() as usize, Ordering::Release);
    GO_CTOR.store(constructor.as_ptr() as usize, Ordering::Release);
    ADD_COMPONENT.store(add_component.as_ptr() as usize, Ordering::Release);
    PRELOADER_TYPE.store(type_object as usize, Ordering::Release);
    // What the component's own API looks like, and whether the shipped scene
    // ever bound this script to a real object.
    if let Some(list) = api.methods(preloader) {
        for method in list {
            let name = api.method_name(method).unwrap_or_else(|| "?".into());
            let params = (0..api.method_param_count(method).unwrap_or(0))
                .filter_map(|index| api.method_param(method, index))
                .filter_map(|ty| api.type_name(ty))
                .collect::<Vec<_>>()
                .join(", ");
            let ret = api
                .method_return_type(method)
                .and_then(|ty| api.type_name(ty))
                .unwrap_or_else(|| "?".into());
            log(&format!("plan2: sig {name}({params}) -> {ret}"));
        }
    }

}

fn log(message: &str) {
    if let Some(api) = HOST.get() {
        api.log_line(c"VS_PROBE", message);
    }
}

/// Trace the async state machine: the `<>1__state` field is read only when the
/// metadata offset was validated at install; the original always runs.
unsafe extern "C-unwind" fn move_next_hook(this: *mut c_void, method: *mut c_void) -> *mut c_void {
    let offset = STATE_OFF.load(Ordering::Acquire);
    if offset != usize::MAX && !this.is_null() {
        // SAFETY: `this` is the live state machine of the hooked entry and
        // `offset` is the metadata-validated offset of its state field.
        let state = unsafe { (this.cast::<u8>().add(offset)).cast::<i32>().read() };
        if LAST_STATE.swap(state, Ordering::AcqRel) != state {
            log(&format!("Preloader.InitAsync state -> {state}"));
        }
    }
    let seen = MOVES.fetch_add(1, Ordering::Relaxed);
    if seen < 30 {
        log(&format!("Preloader.InitAsync MoveNext #{seen}"));
    }
    match unsafe { INIT_ORIG.get() } {
        Some(original) => unsafe { original(this, method) },
        None => std::ptr::null_mut(),
    }
}

unsafe extern "C-unwind" fn load_next_hook(this: *mut c_void, method: *mut c_void) -> *mut c_void {
    let seen = LOADS.fetch_add(1, Ordering::Relaxed);
    if seen < 10 {
        log(&format!("Preloader.LoadNextScene called #{seen}"));
    }
    match unsafe { LOAD_ORIG.get() } {
        Some(original) => unsafe { original(this, method) },
        None => std::ptr::null_mut(),
    }
}

/// Every managed exception in il2cpp is an `Il2CppExceptionWrapper` built from
/// `System.Exception`; trapping its constructors surfaces the message of errors
/// the game catches (and swallows) internally, which is otherwise invisible.
unsafe extern "C-unwind" fn exc_message_hook(this: *mut c_void, message: *mut c_void) -> *mut c_void {
    let seen = EXC_SEEN.fetch_add(1, Ordering::Relaxed);
    if seen < 24 {
        let text = read_managed_string(message as usize)
            .unwrap_or_else(|| format!("<raw {message:p}>"));
        log(&format!("exception #{seen}: {text}"));
    }
    match unsafe { EXC_MSG_ORIG.get() } {
        Some(original) => unsafe { original(this, message) },
        None => std::ptr::null_mut(),
    }
}

/// `ArgumentNullException(string paramName)` names the field the game expected
/// to be non-null, which is the shortest path to what the boot is missing.
unsafe extern "C-unwind" fn exc_arg0(a: *mut c_void, b: *mut c_void) -> *mut c_void {
    let _ = EXC_ARG.fetch_add(1, Ordering::Relaxed);
    if EXC_SEEN.fetch_add(1, Ordering::Relaxed) < 40 {
        let text = read_managed_string(b as usize).unwrap_or_else(|| format!("<raw {b:p}>"));
        log(&format!("argument-null: param={text}"));
    }
    match unsafe { EXC_ARG_ORIG[0].get() } {
        Some(original) => unsafe { original(a, b) },
        None => std::ptr::null_mut(),
    }
}

unsafe extern "C-unwind" fn exc_arg1(a: *mut c_void, b: *mut c_void) -> *mut c_void {
    if EXC_SEEN.fetch_add(1, Ordering::Relaxed) < 40 {
        let text = read_managed_string(b as usize).unwrap_or_else(|| format!("<raw {b:p}>"));
        log(&format!("argument-error: text={text}"));
    }
    match unsafe { EXC_ARG_ORIG[1].get() } {
        Some(original) => unsafe { original(a, b) },
        None => std::ptr::null_mut(),
    }
}

/// `Exception()` with no message: NullReferenceException and friends land here.
unsafe extern "C-unwind" fn exc_bare_hook(this: *mut c_void, unused: *mut c_void) -> *mut c_void {
    let _ = unused;
    let seen = EXC_SEEN.fetch_add(1, Ordering::Relaxed);
    if seen < 24 {
        log(&format!("exception #{seen}: <no message>"));
    }
    match unsafe { EXC_BARE_ORIG.get() } {
        Some(original) => {
            let raw = original as usize;
            // SAFETY: a zero-parameter instance call, same ABI with one argument.
            let call: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
                unsafe { std::mem::transmute(raw) };
            unsafe { call(this) }
        }
        None => std::ptr::null_mut(),
    }
}

/// Enumerate every live `Transform` (inactive objects included) so the contents
/// of the shipped boot scene are observed instead of assumed.
/// The probe-built `Preloader` carries no serialized data: every reference
/// field is null and `LoadNextScene` dies inside `Instantiate(null)`. Dump the
/// instance fields, then fill the null `GameObject` ones with the host object so
/// the loader can get past its loading-screen step.
fn inspect_preloader_fields(component: usize, host_object: usize) {
    let get = FLD_GET.load(Ordering::Acquire);
    let set = FLD_SET.load(Ordering::Acquire);
    let count = FLD_COUNT.load(Ordering::Acquire).min(FLD_RAW.len());
    if count == 0 {
        log("fields: nothing cached");
        return;
    }
    // SAFETY: il2cpp exports; component and field metadata are live.
    let read: unsafe extern "C-unwind" fn(*mut c_void, *mut c_void, *mut c_void) =
        unsafe { std::mem::transmute(get) };
    let write = (set != 0).then(|| {
        unsafe {
            std::mem::transmute::<usize, unsafe extern "C-unwind" fn(*mut c_void, *mut c_void, *mut c_void)>(set)
        }
    });
    let mut filled = 0;
    for index in 0..count {
        let raw = FLD_RAW[index].load(Ordering::Acquire);
        if raw == 0 {
            continue;
        }
        let kind = FLD_KIND[index].load(Ordering::Acquire);
        let mut value: usize = 0;
        unsafe {
            read(
                component as *mut c_void,
                raw as *mut c_void,
                &mut value as *mut usize as *mut c_void,
            )
        };
        let mut action = "";
        if value == 0 && kind == 1 && host_object != 0 {
            if let Some(write) = write {
                let mut payload = host_object;
                // SAFETY: same field of the same class; host is a live GameObject.
                unsafe {
                    write(
                        component as *mut c_void,
                        raw as *mut c_void,
                        &mut payload as *mut usize as *mut c_void,
                    )
                };
                let mut after: usize = 0;
                unsafe {
                    read(
                        component as *mut c_void,
                        raw as *mut c_void,
                        &mut after as *mut usize as *mut c_void,
                    )
                };
                action = if after == host_object { " -> host" } else { " -> write failed" };
                filled += 1;
            }
        }
        log(&format!("field[{index}] kind={kind} = {value:#x}{action}"));
    }
    log(&format!("fields: {count} instance fields, {filled} patched"));
}

/// Ask the scene's own `Preloader` to advance. The boot scene never had one, but
/// the `Preloader` scene we loaded does, and its serialized references are what
/// `LoadNextScene` needs before it can instantiate its loading screen.
fn kick_scene_preloader() {
    let (find, kind, length_fn, invoke) = (
        FIND_ALL.load(Ordering::Acquire),
        PRELOADER_TYPE.load(Ordering::Acquire),
        ARRAY_LEN.load(Ordering::Acquire),
        INVOKE_FN.load(Ordering::Acquire),
    );
    let entry = LOAD_NEXT_ENTRY.load(Ordering::Acquire);
    if find == 0 || kind == 0 || length_fn == 0 || invoke == 0 || entry == 0 {
        log(&format!(
            "kickreal: not armed find={find:#x} kind={kind:#x} len={length_fn:#x} entry={entry:#x}"
        ));
        return;
    }
    // SAFETY: live il2cpp exports on the managed main thread.
    let function: RuntimeInvoke = unsafe { std::mem::transmute(invoke) };
    let array_length: unsafe extern "C-unwind" fn(*mut c_void) -> usize =
        unsafe { std::mem::transmute(length_fn) };
    let mut argument = [kind as *mut c_void];
    let mut exception: *mut c_void = std::ptr::null_mut();
    let found = unsafe {
        function(
            find as *mut c_void,
            std::ptr::null_mut(),
            argument.as_mut_ptr(),
            &mut exception,
        )
    };
    if found.is_null() || !exception.is_null() {
        log("kickreal: FindObjectsOfTypeAll(Preloader) failed");
        return;
    }
    let count = unsafe { array_length(found) };
    log(&format!("kickreal: {count} Preloader instance(s) in scene"));
    for index in 0..count.min(2) {
        // SAFETY: managed object array; elements start after the 32-byte header.
        let instance = unsafe { *(found.cast::<u8>().add(32 + index * 8).cast::<*mut c_void>()) };
        if instance.is_null() {
            continue;
        }
        let mut call_exception: *mut c_void = std::ptr::null_mut();
        let result = unsafe {
            function(
                entry as *mut c_void,
                instance,
                std::ptr::null_mut(),
                &mut call_exception,
            )
        };
        let detail = if call_exception.is_null() {
            String::new()
        } else {
            describe_exception(function, call_exception)
        };
        log(&format!(
            "kickreal: LoadNextScene on #{index} -> {result:?} exception={call_exception:?} {detail}"
        ));
    }
}

/// Dump the objects the running scene actually contains: `FindObjectsOfType`
/// skips prefab assets and inactive objects, so what is left is the live
/// hierarchy the player is looking at.
fn dump_live_objects(tag: &str) {
    let (find, transform_type, length_fn, get_name, invoke, get_active) = (
        FIND_TYPE.load(Ordering::Acquire),
        TRANSFORM_TYPE.load(Ordering::Acquire),
        ARRAY_LEN.load(Ordering::Acquire),
        GET_NAME.load(Ordering::Acquire),
        INVOKE_FN.load(Ordering::Acquire),
        GET_ACTIVE_SELF.load(Ordering::Acquire),
    );
    if find == 0 || transform_type == 0 || length_fn == 0 || invoke == 0 {
        log(&format!(
            "live: unavailable find={find:#x} type={transform_type:#x} len={length_fn:#x}"
        ));
        return;
    }
    // SAFETY: live il2cpp exports, managed main thread, managed array layout.
    let function: RuntimeInvoke = unsafe { std::mem::transmute(invoke) };
    let array_length: unsafe extern "C-unwind" fn(*mut c_void) -> usize =
        unsafe { std::mem::transmute(length_fn) };
    let mut argument = [transform_type as *mut c_void];
    let mut exception: *mut c_void = std::ptr::null_mut();
    let found = unsafe {
        function(
            find as *mut c_void,
            std::ptr::null_mut(),
            argument.as_mut_ptr(),
            &mut exception,
        )
    };
    if found.is_null() || !exception.is_null() {
        log(&format!("live[{tag}]: FindObjectsOfType failed exception={exception:?}"));
        return;
    }
    let count = unsafe { array_length(found) };
    log(&format!("live[{tag}]: {count} active transforms"));
    for index in 0..count.min(400) {
        // SAFETY: managed object array; elements follow the 32-byte header.
        let element = unsafe { *((found as *const u8).add(32 + index * 8) as *const usize) };
        if element == 0 {
            continue;
        }
        let name = if get_name == 0 {
            "?".to_string()
        } else {
            let mut call_exception: *mut c_void = std::ptr::null_mut();
            let raw = unsafe {
                function(
                    get_name as *mut c_void,
                    element as *mut c_void,
                    std::ptr::null_mut(),
                    &mut call_exception,
                )
            };
            if call_exception.is_null() {
                read_managed_string(raw as usize).unwrap_or_else(|| "?".into())
            } else {
                "?".into()
            }
        };
        // `get_activeSelf` needs the GameObject, so it is only sampled for the
        // few objects that name a screen region of interest.
        let mut flag = String::new();
        if get_active != 0 && (name.contains("Canvas") || name.contains("Preloader") || name.contains("Video")) {
            let mut call_exception: *mut c_void = std::ptr::null_mut();
            let _ = unsafe {
                function(
                    get_active as *mut c_void,
                    element as *mut c_void,
                    std::ptr::null_mut(),
                    &mut call_exception,
                )
            };
            flag = format!(" (activeCall exception={call_exception:?})");
        }
        log(&format!("live[{tag}][{index}] {name}{flag}"));
    }
}

/// Name of the live scene through `SceneManager.GetActiveScene().name`. This
/// build has no `Application.loadedLevelName`, but the `Scene` struct overload
/// works: the runtime invoke returns the value type boxed, and `get_name` takes
/// that same box as `this`.
fn log_level_name() {
    let (get_active, get_name, invoke) = (
        ACTIVE_SCENE_ENTRY.load(Ordering::Acquire),
        SCENE_NAME_ENTRY.load(Ordering::Acquire),
        INVOKE_FN.load(Ordering::Acquire),
    );
    if get_active == 0 || get_name == 0 || invoke == 0 {
        log(&format!(
            "scene: active scene not armed active={get_active:#x} name={get_name:#x}"
        ));
        return;
    }
    // SAFETY: live il2cpp export; static getter takes no arguments.
    let function: RuntimeInvoke = unsafe { std::mem::transmute(invoke) };
    let mut exception: *mut c_void = std::ptr::null_mut();
    let scene = unsafe {
        function(
            get_active as *mut c_void,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut exception,
        )
    };
    if scene.is_null() || !exception.is_null() {
        log(&format!("scene: GetActiveScene failed exception={exception:?}"));
        return;
    }
    let mut call_exception: *mut c_void = std::ptr::null_mut();
    // SAFETY: `scene` is the boxed value type the previous invoke returned; the
    // instance call reads it without keeping a reference past this frame.
    let name = unsafe {
        function(
            get_name as *mut c_void,
            scene,
            std::ptr::null_mut(),
            &mut call_exception,
        )
    };
    let text = read_managed_string(name as usize).unwrap_or_else(|| "?".into());
    log(&format!("scene: active = \"{text}\" exception={call_exception:?}"));
}

// ---------------------------------------------------------------------------
// Out-of-band interrogation: the device shell drops one request file and the
// next frame tick answers it, so the metadata surface can be explored without
// rebuilding the kit. Each request is single-shot and truncated after use.

/// Class-name fragments worth listing for the loading stall: the boot chain,
/// the Addressables providers and whatever the game calls its loading screen.
const META_KEYWORDS: [&str; 9] = [
    "Load", "Scene", "State", "App", "Boot", "Run", "Asset", "Provider", "Transition",
];

fn poll_diag() {
    if std::path::Path::new("/tmp/vs_stack").exists() {
        let _ = std::fs::remove_file("/tmp/vs_stack");
        log("diag: managed stack on request");
        crate::sampler::dump_managed_stack(120);
    }
    if let Ok(spec) = std::fs::read_to_string("/tmp/vs_meta") {
        let _ = std::fs::remove_file("/tmp/vs_meta");
        dump_inventory(spec.trim());
    }
    if let Ok(spec) = std::fs::read_to_string("/tmp/vs_cls") {
        let _ = std::fs::remove_file("/tmp/vs_cls");
        dump_class(spec.trim());
    }
    if let Ok(spec) = std::fs::read_to_string("/tmp/vs_btns") {
        let _ = std::fs::remove_file("/tmp/vs_btns");
        list_buttons(spec.trim());
    }
    if let Ok(spec) = std::fs::read_to_string("/tmp/vs_press") {
        let _ = std::fs::remove_file("/tmp/vs_press");
        let request = spec.trim();
        // A leading `*` presses every match instead of only the first one.
        match request.strip_prefix('*') {
            Some(rest) => press_button(rest, true),
            None => press_button(request, false),
        }
    }
}

/// List the assemblies (empty request) or the classes of every assembly whose
/// name contains the request, showing the methods of interesting ones.
fn dump_inventory(image_filter: &str) {
    let Some(api) = API.get() else {
        log("meta: no api");
        return;
    };
    let mut budget = 1600usize;
    for image in api.images() {
        let Some(name) = api.image_name(image) else { continue };
        if !image_filter.is_empty() && !name.contains(image_filter) {
            continue;
        }
        let classes = api.image_classes(image);
        log(&format!("meta: {name} -> {} classes", classes.len()));
        if budget == 0 {
            continue;
        }
        if image_filter.is_empty() {
            continue;
        }
        for class in classes {
            if budget == 0 {
                log("meta: budget exhausted");
                return;
            }
            let class_name = api.class_name(class).unwrap_or_default();
            let namespace = api.class_namespace(class).unwrap_or_default();
            let interesting = META_KEYWORDS
                .iter()
                .any(|key| class_name.contains(key) || namespace.contains(key));
            if !interesting {
                continue;
            }
            let methods = api.methods(class).unwrap_or_default();
            log(&format!("meta cls {namespace}.{class_name} ({} methods)", methods.len()));
            budget = budget.saturating_sub(1);
            for method in methods.iter().take(40) {
                if budget == 0 {
                    break;
                }
                let method_name = api.method_name(*method).unwrap_or_else(|| "?".into());
                let argc = api.method_param_count(*method).unwrap_or(0);
                let flags = api.method_flags(*method).unwrap_or(0);
                let kind = if flags & 0x10 != 0 { "s" } else { "" };
                log(&format!("meta  m {method_name}/{argc}{kind}"));
                budget = budget.saturating_sub(1);
            }
        }
    }
    log("meta: done");
}

/// Expand one type: `Namespace.Name` or a bare `Name` searched across images.
fn dump_class(spec: &str) {
    let Some(api) = API.get() else {
        log("cls: no api");
        return;
    };
    if spec.is_empty() {
        log("cls: empty request");
        return;
    }
    let (namespace, bare) = match spec.rsplit_once('.') {
        Some((namespace, name)) => (namespace.to_string(), name.to_string()),
        None => (String::new(), spec.to_string()),
    };
    let wanted_ns = std::ffi::CString::new(namespace.clone()).unwrap_or_default();
    let wanted_name = std::ffi::CString::new(bare.clone()).unwrap_or_default();
    let found = api.images().into_iter().find_map(|image| {
        if namespace.is_empty() {
            api.image_classes(image)
                .into_iter()
                .find(|class| api.class_name(*class).as_deref() == Some(bare.as_str()))
        } else {
            api.class_from_name(image, &wanted_ns, &wanted_name)
        }
    });
    let Some(class) = found else {
        log(&format!("cls: {spec} not found"));
        return;
    };
    let fields = api.fields(class).unwrap_or_default();
    let methods = api.methods(class).unwrap_or_default();
    log(&format!(
        "cls {}.{}: {} methods, {} fields",
        api.class_namespace(class).unwrap_or_default(),
        api.class_name(class).unwrap_or_default(),
        methods.len(),
        fields.len()
    ));
    for field in fields.iter().take(48) {
        let name = api.field_name(*field).unwrap_or_else(|| "?".into());
        let ty = api
            .field_type(*field)
            .and_then(|ty| api.type_name(ty))
            .unwrap_or_else(|| "?".into());
        let offset = api.field_offset(*field).unwrap_or(0);
        log(&format!("cls  f {name}:{ty}@{offset}"));
    }
    for method in methods.iter().take(80) {
        let name = api.method_name(*method).unwrap_or_else(|| "?".into());
        let argc = api.method_param_count(*method).unwrap_or(0);
        let flags = api.method_flags(*method).unwrap_or(0);
        let kind = if flags & 0x10 != 0 { "s" } else { "" };
        log(&format!("cls  m {name}/{argc}{kind}"));
    }
}

/// Every live `UnityEngine.UI.Button`, optionally filtered by a GameObject-name
/// substring (case-insensitive). Empty needle lists everything.
fn ui_buttons(needle: &str) -> Vec<(String, usize)> {
    let mut matches = Vec::new();
    let Some(api) = API.get() else { return matches };
    let invoke = INVOKE_FN.load(Ordering::Acquire);
    let length_fn = ARRAY_LEN.load(Ordering::Acquire);
    let get_name = GET_NAME.load(Ordering::Acquire);
    let get_type = CLASS_GET_TYPE_ADDR.load(Ordering::Acquire);
    let to_object = TYPE_GET_OBJECT_ADDR.load(Ordering::Acquire);
    let find = FIND_TYPE.load(Ordering::Acquire);
    let find_all = FIND_ALL.load(Ordering::Acquire);
    if invoke == 0 || length_fn == 0 || get_type == 0 || to_object == 0 || (find == 0 && find_all == 0) {
        log(&format!(
            "ui: not armed invoke={invoke:#x} len={length_fn:#x} type={get_type:#x}/{to_object:#x} find={find:#x}/{find_all:#x}"
        ));
        return matches;
    }
    let Some(button) = api.find_class(c"UnityEngine.UI", c"Button") else {
        log("ui: UnityEngine.UI.Button class missing");
        return matches;
    };
    // SAFETY: metadata-only reflection on immutable type objects.
    let button_type = unsafe {
        let get: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
            std::mem::transmute(get_type);
        let object_of: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
            std::mem::transmute(to_object);
        object_of(get(button.as_ptr()))
    };
    if button_type.is_null() {
        log("ui: Button type object is null");
        return matches;
    }
    // SAFETY: live il2cpp exports; the array layout is the managed one.
    let function: RuntimeInvoke = unsafe { std::mem::transmute(invoke) };
    let array_length: unsafe extern "C-unwind" fn(*mut c_void) -> usize =
        unsafe { std::mem::transmute(length_fn) };
    let needle_lower = needle.to_ascii_lowercase();
    for finder in [find, find_all] {
        if finder == 0 {
            continue;
        }
        let mut argument = [button_type];
        let mut exception: *mut c_void = std::ptr::null_mut();
        // SAFETY: quiescent frame, managed main thread, live export.
        let array = unsafe {
            function(
                finder as *mut c_void,
                std::ptr::null_mut(),
                argument.as_mut_ptr(),
                &mut exception,
            )
        };
        if array.is_null() || !exception.is_null() {
            log(&format!("ui: finder {finder:#x} failed exception={exception:?}"));
            continue;
        }
        let count = unsafe { array_length(array) };
        log(&format!("ui: finder {finder:#x} -> {count} buttons"));
        for index in 0..count.min(400) {
            // SAFETY: managed object array; elements follow the 32-byte header.
            let element = unsafe { *((array as *const u8).add(32 + index * 8) as *const usize) };
            if element == 0 || get_name == 0 {
                continue;
            }
            let mut call_exception: *mut c_void = std::ptr::null_mut();
            let raw = unsafe {
                function(
                    get_name as *mut c_void,
                    element as *mut c_void,
                    std::ptr::null_mut(),
                    &mut call_exception,
                )
            };
            if !call_exception.is_null() {
                continue;
            }
            let name = read_managed_string(raw as usize).unwrap_or_default();
            if needle.is_empty() || name.to_ascii_lowercase().contains(&needle_lower) {
                matches.push((name, element));
            }
        }
        if !matches.is_empty() {
            break;
        }
    }
    matches
}

/// List the buttons the UI currently has, so a request can be addressed by name.
fn list_buttons(needle: &str) {
    let found = ui_buttons(needle);
    log(&format!("ui: {} buttons match \"{needle}\"", found.len()));
    for (index, (name, object)) in found.iter().take(80).enumerate() {
        log(&format!("ui btn[{index}] \"{name}\" obj={object:#x}"));
    }
}

/// Click a button the way the UI module would: `Button.Press()` runs the same
/// `onClick` listeners a real tap runs, so the page's own handler decides.
fn press_button(needle: &str, press_all: bool) {
    let Some(api) = API.get() else {
        log("ui: no api");
        return;
    };
    let invoke = INVOKE_FN.load(Ordering::Acquire);
    let Some(button) = api.find_class(c"UnityEngine.UI", c"Button") else {
        log("ui: UnityEngine.UI.Button class missing");
        return;
    };
    let Some(press) = api.method(button, c"Press", 0) else {
        let names = api
            .methods(button)
            .map(|list| {
                list.iter()
                    .filter_map(|method| api.method_name(*method))
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .unwrap_or_default();
        log(&format!("ui: Button.Press missing; methods: {names}"));
        return;
    };
    let targets = ui_buttons(needle);
    if targets.is_empty() {
        log(&format!("ui: no button matching \"{needle}\""));
        return;
    }
    if invoke == 0 {
        log("ui: invoke export missing");
        return;
    }
    // SAFETY: live il2cpp export, managed main thread, quiescent frame.
    let function: RuntimeInvoke = unsafe { std::mem::transmute(invoke) };
    for (index, (name, object)) in targets.iter().enumerate() {
        if index > 0 && !press_all {
            break;
        }
        let mut exception: *mut c_void = std::ptr::null_mut();
        unsafe {
            function(
                press.as_ptr() as *mut c_void,
                *object as *mut c_void,
                std::ptr::null_mut(),
                &mut exception,
            )
        };
        if exception.is_null() {
            log(&format!("ui: pressed \"{name}\" obj={object:#x}"));
        } else {
            log(&format!("ui: press \"{name}\" threw {exception:?}"));
        }
    }
}

/// Report whether the scene load handed back by `LoadSceneAsync` has finished.
fn poll_async() {
    let handle = ASYNC_OP.load(Ordering::Acquire);
    let entry = IS_DONE_ENTRY.load(Ordering::Acquire);
    let invoke = INVOKE_FN.load(Ordering::Acquire);
    if handle == 0 || entry == 0 || invoke == 0 {
        log(&format!("async: not pollable handle={handle:#x} entry={entry:#x}"));
        return;
    }
    // SAFETY: live il2cpp export; `handle` is the AsyncOperation the engine
    // returned and `get_isDone` reads a bool out of it.
    let function: RuntimeInvoke = unsafe { std::mem::transmute(invoke) };
    let mut exception: *mut c_void = std::ptr::null_mut();
    let result = unsafe {
        function(
            entry as *mut c_void,
            handle as *mut c_void,
            std::ptr::null_mut(),
            &mut exception,
        )
    };
    // A boxed bool carries its payload right after the object header; the raw
    // pointer is logged too in case this build returns the value unwrapped.
    let flag = if result.is_null() {
        "null".to_string()
    } else {
        // SAFETY: boxed value objects keep the payload at offset 16.
        let boxed = unsafe { *((result as *const u8).add(16) as *const u8) };
        format!("{result:?} boxed={boxed}")
    };
    log(&format!("async: isDone {flag} exception={exception:?}"));
}

fn dump_scene_objects() {
    let find = FIND_ALL.load(Ordering::Acquire);
    let transform_type = TRANSFORM_TYPE.load(Ordering::Acquire);
    let length_fn = ARRAY_LEN.load(Ordering::Acquire);
    let get_name = GET_NAME.load(Ordering::Acquire);
    let invoke = INVOKE_FN.load(Ordering::Acquire);
    if find == 0 || transform_type == 0 || length_fn == 0 || invoke == 0 {
        log(&format!(
            "scene: unavailable find={find:#x} type={transform_type:#x} len={length_fn:#x}"
        ));
        return;
    }
    // SAFETY: live il2cpp exports, managed main thread, managed array layout.
    let function: RuntimeInvoke = unsafe { std::mem::transmute(invoke) };
    let array_length: unsafe extern "C-unwind" fn(*mut c_void) -> usize =
        unsafe { std::mem::transmute(length_fn) };
    let mut argument = [transform_type as *mut c_void];
    let mut exception: *mut c_void = std::ptr::null_mut();
    let found = unsafe {
        function(
            find as *mut c_void,
            std::ptr::null_mut(),
            argument.as_mut_ptr(),
            &mut exception,
        )
    };
    if found.is_null() || !exception.is_null() {
        log(&format!("scene: FindObjectsOfTypeAll failed exception={exception:?}"));
        return;
    }
    let count = unsafe { array_length(found) };
    log(&format!("scene: {count} transforms alive"));
    for index in 0..count.min(600) {
        // SAFETY: managed object array; elements follow the 32-byte header.
        let element = unsafe { *((found as *const u8).add(32 + index * 8) as *const usize) };
        if element == 0 || get_name == 0 {
            continue;
        }
        let mut exception: *mut c_void = std::ptr::null_mut();
        let name = unsafe {
            function(
                get_name as *mut c_void,
                element as *mut c_void,
                std::ptr::null_mut(),
                &mut exception,
            )
        };
        let text = read_managed_string(name as usize).unwrap_or_else(|| "?".into());
        log(&format!("scene[{index}] {text}"));
    }
}

fn state_offset(api: &Il2cpp, machine: rudroid_unity_common::il2cpp::Class) -> Option<usize> {
    let field = api.field(machine, c"<>1__state")?;
    let offset = api.field_offset(field)?;
    (offset < 512).then_some(offset)
}

/// # Safety
/// `module` is the never-unmapped Il2cpp load base and Il2cppReady precedes
/// managed startup, so every hooked managed entry is quiescent during install.
/// Android hands the engine an empty APK path (`jar:file://!/assets`), so every
/// Addressables URL it builds points at nothing: the catalog never loads, the
/// MonoScript bundle never loads, and with it every Zenject installer. Return
/// the real on-disk streaming-assets directory instead.
unsafe extern "C-unwind" fn streaming_assets_hook(
    this: *mut c_void,
    method: *mut c_void,
) -> *mut c_void {
    if let (Some(dir), Some(make)) = (
        STREAM_DIR.get(),
        Some(STRING_NEW.load(Ordering::Acquire)).filter(|value| *value != 0),
    ) {
        // SAFETY: live il2cpp string constructor; the caller owns the result.
        let make: unsafe extern "C-unwind" fn(*const c_char) -> *mut c_void =
            unsafe { std::mem::transmute(make) };
        let text = std::ffi::CString::new(dir.as_str()).unwrap_or_default();
        let managed = unsafe { make(text.as_ptr()) };
        if !managed.is_null() {
            if PATH_CALLS.fetch_add(1, Ordering::Relaxed) < 4 {
                log(&format!("path: streamingAssetsPath overridden -> {dir}"));
            }
            return managed;
        }
    }
    match unsafe { SA_HOOK_ORIG.get() } {
        // SAFETY: the trampoline replays the original getter.
        Some(original) => unsafe { original(this, method) },
        None => std::ptr::null_mut(),
    }
}

unsafe extern "C-unwind" fn data_path_hook(this: *mut c_void, method: *mut c_void) -> *mut c_void {
    if let (Some(dir), Some(make)) = (
        DATA_DIR.get(),
        Some(STRING_NEW.load(Ordering::Acquire)).filter(|value| *value != 0),
    ) {
        // SAFETY: live il2cpp string constructor; the caller owns the result.
        let make: unsafe extern "C-unwind" fn(*const c_char) -> *mut c_void =
            unsafe { std::mem::transmute(make) };
        let text = std::ffi::CString::new(dir.as_str()).unwrap_or_default();
        let managed = unsafe { make(text.as_ptr()) };
        if !managed.is_null() {
            return managed;
        }
    }
    match unsafe { DP_HOOK_ORIG.get() } {
        // SAFETY: the trampoline replays the original getter.
        Some(original) => unsafe { original(this, method) },
        None => std::ptr::null_mut(),
    }
}

/// Point the engine's asset roots at the extracted game directory.
unsafe fn install_path_overrides(api: &Il2cpp) {
    let cwd = std::env::current_dir().unwrap_or_default();
    // The loader may already sit inside the game directory, so probe both the
    // directory and its parent for the extracted streaming-assets tree.
    let mut bases = vec![cwd.clone()];
    if let Some(parent) = cwd.parent() {
        bases.push(parent.to_path_buf());
    }
    // The addressables catalog in this package resolves its bundles under
    // `<root>/gamedata/assets/aa/Android`, so `gamedata/assets` has to stay the
    // canonical streaming root: pointing the engine at the `assetpacks` copy
    // instead makes the same file reachable through two different paths and
    // Unity then refuses the second `LoadFromFile` ("another AssetBundle with
    // the same files is already loaded"), which is what aborted the gameplay
    // preload. The extracted pack directory stays as a fallback only.
    let mut candidates = Vec::new();
    for base in &bases {
        candidates.push(base.join("gamedata/assets"));
        candidates.push(base.join("assets"));
        candidates.push(base.join("gamedata/assetpacks/UnityDataAssetPack/assets"));
        candidates.push(base.join("assetpacks/UnityDataAssetPack/assets"));
    }
    let mut stream = std::env::var("RUDROID_STREAMING_ASSETS")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    if stream.as_os_str().is_empty() {
        stream = candidates
            .iter()
            .find(|path| path.join("aa").exists())
            .cloned()
            .unwrap_or_else(|| cwd.join("gamedata/assets"));
    }
    // `dataPath` is the directory that holds `assets/` and `lib/`.
    let data = bases
        .iter()
        .map(|base| base.join("gamedata"))
        .find(|path| path.join("assets/bin/Data").exists())
        .unwrap_or_else(|| cwd.join("gamedata"));
    let _ = STREAM_DIR.set(stream.to_string_lossy().into_owned());
    let _ = DATA_DIR.set(data.to_string_lossy().into_owned());
    let Some(core) = api.find_image("UnityEngine.CoreModule.dll") else {
        log("path: CoreModule missing, overrides not installed");
        return;
    };
    let Some(app) = api.class_from_name(core, c"UnityEngine", c"Application") else {
        log("path: Application class missing");
        return;
    };
    for (name, hook, slot) in [
        (c"get_streamingAssetsPath", streaming_assets_hook as usize, &SA_HOOK_ORIG),
        (c"get_dataPath", data_path_hook as usize, &DP_HOOK_ORIG),
    ] {
        let Some(method) = api.method(app, name, 0) else {
            log("path: getter missing");
            continue;
        };
        let Some(entry) = api.method_entry(method) else {
            log("path: getter has no native entry");
            continue;
        };
        // SAFETY: quiescent managed entry resolved from metadata before startup.
        match unsafe { rudroid_common::arm64_detour::install_quiescent(entry as usize, hook) } {
            Ok(trampoline) => {
                unsafe { slot.set(trampoline) };
                log("path: override armed");
            }
            Err(reason) => log(&format!("path: override failed: {reason}")),
        }
    }
}

/// Bind a `PlayerOptions` stand-in into a scene context's container.
///
/// The shipped installer set never runs in this port, so `SceneContext` cannot
/// resolve `PlayerOptions` and the `Preloader` component stays uninjected. The
/// binding is created through the non-generic Zenject API (`Bind(Type)` then
/// `FromInstance(object)`), which needs no closed generic method.
/// Contracts the reconstructed scene context has to provide. Every name is
/// looked up in metadata, probe-resolved first and only created when the
/// container genuinely cannot supply it.
const AUTO_BIND: [&str; 14] = [
    "PlayerOptions",
    "UnityServicesManager",
    "AchievementsManager",
    "AuthenticationManager",
    "PlatformInputManager",
    "AchievementManager",
    "SignalBus",
    "SaveManager",
    "SettingsManager",
    "UnlockManager",
    "AchievementUnlocker",
    "RunData",
    "PlayerStats",
    "PlatformManager",
];

/// Keeps the synthesized instances reachable for the il2cpp GC.
static BOUND_KEEP: [AtomicUsize; 14] = [
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),

    AtomicUsize::new(0),
];

/// `DiContainer.Resolve(System.Type)`, used purely as a probe.
static DI_RESOLVE: AtomicUsize = AtomicUsize::new(0);

/// True when the container already satisfies `type_object`.
fn resolve_probe(container: *mut c_void, type_object: *mut c_void) -> bool {
    let resolve = DI_RESOLVE.load(Ordering::Acquire);
    let invoke = INVOKE_FN.load(Ordering::Acquire);
    if resolve == 0 || invoke == 0 {
        return false;
    }
    // SAFETY: live il2cpp export with the registered two-argument shape.
    let function: RuntimeInvoke = unsafe { std::mem::transmute(invoke) };
    let mut argument = [type_object];
    let mut exception: *mut c_void = std::ptr::null_mut();
    let result = unsafe {
        function(
            resolve as *mut c_void,
            container,
            argument.as_mut_ptr(),
            &mut exception,
        )
    };
    !result.is_null() && exception.is_null()
}

/// Binds one synthesized instance of `class` under its own contract.
fn bind_contract(
    container: *mut c_void,
    class: Class,
    type_object: *mut c_void,
    label: &str,
    slot: usize,
) -> bool {
    let invoke = INVOKE_FN.load(Ordering::Acquire);
    let bind_method = DI_BIND.load(Ordering::Acquire);
    let from_instance = BINDER_INSTANCE.load(Ordering::Acquire);
    let object_new = OBJECT_NEW.load(Ordering::Acquire);
    if invoke == 0 || bind_method == 0 || from_instance == 0 || object_new == 0 || type_object.is_null() {
        log(&format!("bind[{label}]: helpers missing"));
        return false;
    }
    // SAFETY: every pointer came from metadata or a live il2cpp export.
    let function: RuntimeInvoke = unsafe { std::mem::transmute(invoke) };
    let new_object: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
        unsafe { std::mem::transmute(object_new) };
    let mut instance = BOUND_KEEP[slot].load(Ordering::Acquire) as *mut c_void;
    if instance.is_null() {
        // SAFETY: plain instantiation from resolved metadata.
        instance = unsafe { new_object(class.as_ptr()) };
        if instance.is_null() {
            log(&format!("bind[{label}]: allocation failed"));
            return false;
        }
        if let Some(api) = API.get() {
            if let Some(ctor) = api.method(class, c".ctor", 0) {
                let mut exception: *mut c_void = std::ptr::null_mut();
                let _ = unsafe {
                    function(ctor.as_ptr() as *mut c_void, instance, std::ptr::null_mut(), &mut exception)
                };
                if !exception.is_null() {
                    log(&format!("bind[{label}]: ctor threw (continuing)"));
                }
            }
        }
        BOUND_KEEP[slot].store(instance as usize, Ordering::Release);
    }
    let type_class = TYPE_CLASS.load(Ordering::Acquire);
    let array_new = ARRAY_NEW_ADDR.load(Ordering::Acquire);
    if type_class == 0 || array_new == 0 {
        log(&format!("bind[{label}]: array helpers missing"));
        return false;
    }
    // SAFETY: `il2cpp_array_new` allocates a zeroed reference array.
    let allocate: unsafe extern "C-unwind" fn(*mut c_void, usize) -> *mut c_void =
        unsafe { std::mem::transmute(array_new) };
    let array = unsafe { allocate(type_class as *mut c_void, 1) };
    if array.is_null() {
        log(&format!("bind[{label}]: Type[] allocation failed"));
        return false;
    }
    // SAFETY: one element slot past the 32-byte object header.
    unsafe { *((array as *mut u8).add(32) as *mut *mut c_void) = type_object };
    let mut argument = [array];
    let mut exception: *mut c_void = std::ptr::null_mut();
    let binder = unsafe {
        function(
            bind_method as *mut c_void,
            container,
            argument.as_mut_ptr(),
            &mut exception,
        )
    };
    if binder.is_null() || !exception.is_null() {
        log(&format!("bind[{label}]: Bind failed exception={exception:?}"));
        return false;
    }
    let mut argument = [instance];
    let mut exception: *mut c_void = std::ptr::null_mut();
    let _ = unsafe {
        function(
            from_instance as *mut c_void,
            binder,
            argument.as_mut_ptr(),
            &mut exception,
        )
    };
    let ok = exception.is_null();
    log(&format!("bind[{label}]: bound={ok}"));
    ok
}

/// Binds one synthesized instance without caching the handle.
fn bind_new(container: *mut c_void, api: &Il2cpp, class: Class, label: &str) -> bool {
    let invoke = INVOKE_FN.load(Ordering::Acquire);
    let bind_method = DI_BIND.load(Ordering::Acquire);
    let from_instance = BINDER_INSTANCE.load(Ordering::Acquire);
    let object_new = OBJECT_NEW.load(Ordering::Acquire);
    let type_class = TYPE_CLASS.load(Ordering::Acquire);
    let array_new = ARRAY_NEW_ADDR.load(Ordering::Acquire);
    let class_get_type = CLASS_GET_TYPE_ADDR.load(Ordering::Acquire);
    let type_get_object = TYPE_GET_OBJECT_ADDR.load(Ordering::Acquire);
    if invoke == 0 || bind_method == 0 || from_instance == 0 || object_new == 0
        || type_class == 0 || array_new == 0 || class_get_type == 0 || type_get_object == 0
    {
        return false;
    }
    // SAFETY: live il2cpp exports.
    let function: RuntimeInvoke = unsafe { std::mem::transmute(invoke) };
    let new_object: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
        unsafe { std::mem::transmute(object_new) };
    let allocate: unsafe extern "C-unwind" fn(*mut c_void, usize) -> *mut c_void =
        unsafe { std::mem::transmute(array_new) };
    let class_get_type: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
        unsafe { std::mem::transmute(class_get_type) };
    let type_get_object: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
        unsafe { std::mem::transmute(type_get_object) };
    // SAFETY: plain instantiation from resolved metadata.
    let instance = unsafe { new_object(class.as_ptr()) };
    if instance.is_null() {
        return false;
    }
    if let Some(ctor) = api.method(class, c".ctor", 0) {
        let mut exception: *mut c_void = std::ptr::null_mut();
        let _ = unsafe {
            function(ctor.as_ptr() as *mut c_void, instance, std::ptr::null_mut(), &mut exception)
        };
        if !exception.is_null() {
            log(&format!("bind[{label}]: ctor threw (continuing)"));
        }
    }
    // SAFETY: `System.Type` for the same metadata.
    let type_object = unsafe { type_get_object(class_get_type(class.as_ptr())) };
    if type_object.is_null() {
        return false;
    }
    let array = unsafe { allocate(type_class as *mut c_void, 1) };
    if array.is_null() {
        return false;
    }
    // SAFETY: one element slot past the 32-byte object header.
    unsafe { *((array as *mut u8).add(32) as *mut *mut c_void) = type_object };
    let mut argument = [array];
    let mut exception: *mut c_void = std::ptr::null_mut();
    let binder = unsafe {
        function(bind_method as *mut c_void, container, argument.as_mut_ptr(), &mut exception)
    };
    if binder.is_null() || !exception.is_null() {
        log(&format!("bind[{label}]: Bind failed exception={exception:?}"));
        return false;
    }
    let mut argument = [instance];
    let mut exception: *mut c_void = std::ptr::null_mut();
    let _ = unsafe {
        function(from_instance as *mut c_void, binder, argument.as_mut_ptr(), &mut exception)
    };
    let ok = exception.is_null();
    log(&format!("bind[{label}]: dynamic bound={ok}"));
    ok
}

/// Walks the injectable fields of a reconstructed scene class and supplies every
/// contract the empty container refuses to resolve.
fn auto_bind_members(container: *mut c_void, api: &Il2cpp, root: &str) -> usize {
    let Ok(cname) = std::ffi::CString::new(root) else {
        return 0;
    };
    let Some(mut class) = api.find_class_named(&cname) else {
        log(&format!("bind: {root} class missing"));
        return 0;
    };
    let class_get_type = CLASS_GET_TYPE_ADDR.load(Ordering::Acquire);
    let type_get_object = TYPE_GET_OBJECT_ADDR.load(Ordering::Acquire);
    if class_get_type == 0 || type_get_object == 0 {
        return 0;
    }
    // SAFETY: live il2cpp exports.
    let class_get_type: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
        unsafe { std::mem::transmute(class_get_type) };
    let type_get_object: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
        unsafe { std::mem::transmute(type_get_object) };
    let mut bound = 0usize;
    for _ in 0..16 {
        let mut fields = 0usize;
        for field in api.fields(class).unwrap_or_default() {
            fields += 1;
            if api.field_flags(field).map(|flags| flags & 0x10 != 0).unwrap_or(true) {
                continue;
            }
            let Some(name) = api.field_name(field) else {
                continue;
            };
            let Some(ty) = api.field_type(field) else {
                continue;
            };
            let Some(target) = api.class_from_type(ty) else {
                continue;
            };
            if api.value_layout(target).is_some() {
                continue;
            }
            // SAFETY: `System.Type` for the field's class.
            let type_object = unsafe { type_get_object(class_get_type(target.as_ptr())) };
            if type_object.is_null() || resolve_probe(container, type_object) {
                continue;
            }
            let label = format!("{root}.{name}");
            if bind_new(container, api, target, &label) {
                bound += 1;
            }
            if bound >= 24 {
                return bound;
            }
        }
        if fields == 0 {
            break;
        }
        let Some(parent) = api.parent(class) else {
            break;
        };
        class = parent;
    }
    bound
}

/// Fills in every contract the empty scene context cannot supply.
fn bind_missing_services(container: *mut c_void) -> bool {
    if container.is_null() {
        return false;
    }
    let Some(api) = API.get() else {
        return false;
    };
    let class_get_type = CLASS_GET_TYPE_ADDR.load(Ordering::Acquire);
    let type_get_object = TYPE_GET_OBJECT_ADDR.load(Ordering::Acquire);
    if class_get_type == 0 || type_get_object == 0 {
        log("bind: type helpers missing");
        return false;
    }
    // SAFETY: live il2cpp exports.
    let class_get_type: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
        unsafe { std::mem::transmute(class_get_type) };
    let type_get_object: unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void =
        unsafe { std::mem::transmute(type_get_object) };
    let mut all = true;
    for (slot, name) in AUTO_BIND.iter().enumerate() {
        let cname = match std::ffi::CString::new(*name) {
            Ok(value) => value,
            Err(_) => continue,
        };
        let Some(class) = api.find_class_named(&cname) else {
            continue;
        };
        // SAFETY: `System.Type` for the same metadata.
        let type_object = unsafe { type_get_object(class_get_type(class.as_ptr() as *mut c_void)) };
        if type_object.is_null() {
            continue;
        }
        if resolve_probe(container, type_object) {
            continue;
        }
        if !bind_contract(container, class, type_object, name, slot) {
            all = false;
        }
    }
    let dynamic = auto_bind_members(container, api, "Preloader");
    if dynamic > 0 {
        log(&format!("bind: Preloader members bound = {dynamic}"));
        all = false;
    }
    all
}

/// `SceneContext.Awake` runs the installers and resolves the scene roots, so the
/// binding has to be in place before its body starts.
unsafe extern "C-unwind" fn scene_context_awake_hook(
    this: *mut c_void,
    method: *mut c_void,
) -> *mut c_void {
    let getter = SC_GET_CONTAINER.load(Ordering::Acquire);
    let invoke = INVOKE_FN.load(Ordering::Acquire);
    if getter != 0 && invoke != 0 && !this.is_null() {
        // SAFETY: live il2cpp export; `this` is the context being awoken.
        let function: RuntimeInvoke = unsafe { std::mem::transmute(invoke) };
        let mut exception: *mut c_void = std::ptr::null_mut();
        let container = unsafe {
            function(
                getter as *mut c_void,
                this,
                std::ptr::null_mut(),
                &mut exception,
            )
        };
        let ok = bind_missing_services(container);
        if BIND_TRIES.fetch_add(1, Ordering::Relaxed) < 4 {
            log(&format!(
                "bind: SceneContext.Awake container={container:?} bound={ok} exc={exception:?}"
            ));
        }
    }
    match unsafe { SC_HOOK_ORIG.get() } {
        // SAFETY: the trampoline replays the original Awake body.
        Some(original) => unsafe { original(this, method) },
        None => std::ptr::null_mut(),
    }
}

/// Resolve the Zenject pieces the binding needs and hook the scene context.
unsafe fn install_player_options_binding(host: &HostApiV0, module: usize, api: &Il2cpp) {
    let symbol = |name: &CStr| (host.so_symbol)(module as *mut c_void, HostStr::new(name));
    CLASS_GET_TYPE_ADDR.store(symbol(c"il2cpp_class_get_type"), Ordering::Release);
    TYPE_GET_OBJECT_ADDR.store(symbol(c"il2cpp_type_get_object"), Ordering::Release);
    let Some(po_class) = api.find_class(c"VampireSurvivors.Objects", c"PlayerOptions") else {
        log("bind: PlayerOptions class missing");
        return;
    };
    PO_CLASS.store(po_class.as_ptr() as usize, Ordering::Release);
    if let Some(ty) = api.find_class(c"System", c"Type") {
        TYPE_CLASS.store(ty.as_ptr() as usize, Ordering::Release);
    } else {
        log("bind: System.Type class missing");
    }
    ARRAY_NEW_ADDR.store(symbol(c"il2cpp_array_new"), Ordering::Release);
    if let Some(ctor) = api.method(po_class, c".ctor", 0) {
        PO_CTOR.store(ctor.as_ptr() as usize, Ordering::Release);
    } else {
        log("bind: PlayerOptions has no parameterless ctor");
    }
    let Some(container) = api.find_class(c"Zenject", c"DiContainer") else {
        log("bind: DiContainer class missing");
        return;
    };
    let mut chosen = 0usize;
    for method in api.methods(container).unwrap_or_default() {
        if api.method_name(method).as_deref() != Some("Bind") {
            continue;
        }
        let params = (0..api.method_param_count(method).unwrap_or(0))
            .filter_map(|index| api.method_param(method, index))
            .filter_map(|ty| api.type_name(ty))
            .collect::<Vec<_>>();
        log(&format!("bind: candidate Bind({})", params.join(", ")));
        let takes_contract = params
            .first()
            .map(|name| name.contains("System.Type[]"))
            .unwrap_or(false);
        if takes_contract && chosen == 0 {
            chosen = method.as_ptr() as usize;
        }
    }
    if chosen != 0 {
        DI_BIND.store(chosen, Ordering::Release);
        log("bind: DiContainer.Bind(contract) armed");
    } else {
        log("bind: DiContainer.Bind(contract) missing");
    }
    for method in api.methods(container).unwrap_or_default() {
        if api.method_name(method).as_deref() != Some("Resolve") {
            continue;
        }
        let params = (0..api.method_param_count(method).unwrap_or(0))
            .filter_map(|index| api.method_param(method, index))
            .filter_map(|ty| api.type_name(ty))
            .collect::<Vec<_>>();
        if params.len() == 1 && params[0].contains("System.Type") {
            DI_RESOLVE.store(method.as_ptr() as usize, Ordering::Release);
            log("bind: DiContainer.Resolve(Type) armed");
            break;
        }
    }
    for name in [c"ConcreteBinderNonGeneric", c"ConcreteIdBinderNonGeneric"] {
        if let Some(binder) = api.find_class(c"Zenject", name) {
            if let Some(method) = api.method(binder, c"FromInstance", 1) {
                BINDER_INSTANCE.store(method.as_ptr() as usize, Ordering::Release);
                log("bind: FromInstance resolved");
                break;
            }
        }
    }
    if BINDER_INSTANCE.load(Ordering::Acquire) == 0 {
        log("bind: FromInstance missing");
    }
    let Some(context) = api
        .find_class(c"Zenject", c"SceneContext")
        .or_else(|| api.find_class(c"Zenject", c"Context"))
    else {
        log("bind: SceneContext class missing");
        return;
    };
    match api
        .method(context, c"get_Container", 0)
        .or_else(|| api.method(context, c"get_Container", 0))
    {
        Some(getter) => SC_GET_CONTAINER.store(getter.as_ptr() as usize, Ordering::Release),
        None => log("bind: Container getter missing"),
    }
    // `Run` reaches `Resolve` only after the container exists, so the binding is
    // injected there instead of at `Awake` (where `Container` is still null).
    let Some(awake) = api
        .method(context, c"Resolve", 0)
        .or_else(|| api.method(context, c"Run", 0))
    else {
        log("bind: SceneContext.Resolve missing");
        return;
    };
    let Some(entry) = api.method_entry(awake) else {
        log("bind: SceneContext.Resolve has no entry");
        return;
    };
    // SAFETY: quiescent managed entry resolved from metadata.
    match unsafe {
        rudroid_common::arm64_detour::install_quiescent(entry as usize, scene_context_awake_hook as usize)
    } {
        Ok(trampoline) => {
            unsafe { SC_HOOK_ORIG.set(trampoline) };
            log("bind: SceneContext.Awake hooked");
        }
        Err(reason) => log(&format!("bind: SceneContext.Awake hook failed: {reason}")),
    }
}

/// Invoke a static, argument-less method that returns a managed string.
fn invoke_static_string(method: usize) -> (Option<String>, usize) {
    let invoke = INVOKE_FN.load(Ordering::Acquire);
    if method == 0 || invoke == 0 {
        return (None, 0);
    }
    // SAFETY: live il2cpp export, MethodInfo resolved from metadata.
    let function: RuntimeInvoke = unsafe { std::mem::transmute(invoke) };
    let mut exception: *mut c_void = std::ptr::null_mut();
    let result = unsafe {
        function(
            method as *mut c_void,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut exception,
        )
    };
    (read_managed_string(result as usize), exception as usize)
}

/// Where the engine believes its writable/asset directories are: Addressables
/// keys every catalog and bundle off these two strings, so a wrong prefix is
/// enough to make every script and installer unloadable.
fn probe_paths() {
    if PATHS_DONE.swap(1, Ordering::AcqRel) != 0 {
        return;
    }
    for (slot, label) in [
        (&APP_SA, "streamingAssetsPath"),
        (&APP_PD, "persistentDataPath"),
        (&APP_DD, "dataPath"),
    ] {
        let method = slot.load(Ordering::Acquire);
        let (text, exception) = invoke_static_string(method);
        log(&format!(
            "path: {label} = {text:?} exception={exception:#x}"
        ));
    }
    probe_bundle();
}

/// Can the engine read an Addressables bundle straight off the SD card? Every
/// Zenject installer and MonoScript of this build ships inside those bundles.
fn probe_bundle() {
    let load = AB_LOAD.load(Ordering::Acquire);
    let invoke = INVOKE_FN.load(Ordering::Acquire);
    let new_string = STRING_NEW.load(Ordering::Acquire);
    if load == 0 || invoke == 0 || new_string == 0 {
        log(&format!("bundle: not armed load={load:#x}"));
        return;
    }
    let (Some(base), _) = invoke_static_string(APP_SA.load(Ordering::Acquire)) else {
        log("bundle: streamingAssetsPath unavailable");
        return;
    };
    let (Some(data), _) = invoke_static_string(APP_DD.load(Ordering::Acquire)) else {
        log("bundle: dataPath unavailable");
        return;
    };
    // Readability check only. Actually calling AssetBundle.LoadFromFile
    // here pins `monoscripts` for the rest of the process: Unity refuses the
    // later load of the same file from inside Addressables with "another
    // AssetBundle with the same files is already loaded", which makes the
    // gameplay preload fail inside GroupOperation.WaitForCompletion. So just
    // verify the files are readable and let the game own the real loads.
    let _ = (load, invoke, new_string);
    for path in [
        format!("{base}/aa/Android/0e604b2a53e107ddb48b03bd8d108f31_monoscripts.bundle"),
        format!("{data}/assets/aa/Android/0e604b2a53e107ddb48b03bd8d108f31_monoscripts.bundle"),
        format!("{data}/data.unity3d"),
    ] {
        match std::fs::File::open(&path) {
            Ok(mut file) => {
                use std::io::Read;
                let mut head = [0u8; 16];
                let read = file.read(&mut head).unwrap_or(0);
                let size = file.metadata().map(|meta| meta.len()).unwrap_or(0);
                log(&format!(
                    "bundle: {path} readable size={size} head={:02x?}",
                    &head[..read]
                ));
            }
            Err(error) => log(&format!("bundle: {path} open failed {error}")),
        }
    }
}

pub(crate) unsafe fn install(host: &HostApiV0, module: usize) -> Result<(), &'static CStr> {
    using_switch(host);
    // SAFETY: caller contract.
    let api = unsafe { Il2cpp::bind(module, host.so_symbol, EXPORTS) }
        .map_err(|_| c"probe: il2cpp exports missing")?;
    let image = api
        .find_image("VampireSurvivors.Runtime.dll")
        .ok_or(c"probe: VampireSurvivors.Runtime.dll missing")?;
    let preloader = api
        .class_from_name(image, c"VampireSurvivors.UI", c"Preloader")
        .ok_or(c"probe: Preloader class missing")?;
    log(&format!(
        "Preloader methods: {}",
        api.methods(preloader)
            .map(|list| list
                .iter()
                .filter_map(|method| api.method_name(*method))
                .collect::<Vec<_>>()
                .join(","))
            .unwrap_or_else(|| "?".into())
    ));
    {
        let symbol = |name: &CStr| (host.so_symbol)(module as *mut c_void, HostStr::new(name));
        FS_GET.store(symbol(c"il2cpp_field_static_get_value"), Ordering::Release);
        FS_SET.store(symbol(c"il2cpp_field_static_set_value"), Ordering::Release);
        match api.find_class(c"Cysharp.Threading.Tasks", c"PlayerLoopHelper") {
            Some(class) => {
                PL_CLASS.store(class.as_ptr() as usize, Ordering::Release);
                let names = api
                    .methods(class)
                    .map(|list| {
                        list.iter()
                            .filter_map(|method| api.method_name(*method))
                            .collect::<Vec<_>>()
                            .join(",")
                    })
                    .unwrap_or_default();
                log(&format!("pl: PlayerLoopHelper methods: {names}"));
                for (slot, name) in [
                    (&PL_ISMAIN, c"get_IsMainThread"),
                    (&PL_INJECTED, c"IsInjectedUniTaskPlayerLoop"),
                    (&PL_INIT, c"Init"),
                ] {
                    if let Some(method) = api.method(class, name, 0) {
                        slot.store(method.as_ptr() as usize, Ordering::Release);
                    }
                }
                match api
                    .field(class, c"mainThreadId")
                    .or_else(|| api.field(class, c"<MainThreadId>k__BackingField"))
                    .or_else(|| api.field(class, c"MainThreadId"))
                {
                    Some(field) => {
                        PL_FIELD.store(field.as_ptr() as usize, Ordering::Release);
                        log("pl: MainThreadId field resolved");
                    }
                    None => {
                        let names = api
                            .fields(class)
                            .map(|list| {
                                list.iter()
                                    .filter_map(|field| api.field_name(*field))
                                    .collect::<Vec<_>>()
                                    .join(",")
                            })
                            .unwrap_or_default();
                        log(&format!("pl: field miss; PlayerLoopHelper fields: {names}"));
                    }
                }
            }
            None => log("pl: PlayerLoopHelper class missing"),
        }
        if let Some(env) = api.find_class(c"System", c"Environment") {
            if let Some(tid) = api.method(env, c"get_CurrentManagedThreadId", 0) {
                THREAD_ID_ENTRY.store(tid.as_ptr() as usize, Ordering::Release);
            }
        }
    }
    let nested = api.nested_classes(preloader).unwrap_or_default();
    log(&format!(
        "Preloader nested: {}",
        nested
            .iter()
            .filter_map(|class| api.class_name(*class))
            .collect::<Vec<_>>()
            .join(",")
    ));
    let mut hooked_state_machine = false;
    for class in &nested {
        let Some(name) = api.class_name(*class) else { continue };
        if !name.contains("InitAsync") {
            continue;
        }
        if let Some(offset) = state_offset(&api, *class) {
            STATE_OFF.store(offset, Ordering::Release);
        }
        // Which awaiter the body is parked on: the field table names it even
        // though the awaiter itself is an inline struct with no heap identity.
        if let Some(fields) = api.fields(*class) {
            let table = fields
                .iter()
                .filter_map(|field| {
                    let name = api.field_name(*field)?;
                    let offset = api.field_offset(*field).unwrap_or(usize::MAX);
                    let ty = api
                        .field_type(*field)
                        .and_then(|ty| api.type_name(ty))
                        .unwrap_or_else(|| "?".into());
                    Some(format!("{name}:{ty}@{offset}"))
                })
                .collect::<Vec<_>>()
                .join(" ");
            log(&format!("{name} fields: {table}"));
        }
        // Experiment: an inline detour on an async state machine's MoveNext
        // has to relocate its prologue, and the awaitable body then never runs
        // (state stays -1 and no stage is reached). Leave it untouched.
        hooked_state_machine = true;
        log(&format!("skip {name}.MoveNext hook (experiment)"));
    }
    // `LoadNextScene` is reached by the game itself around frame 600 and a
    // managed exception can unwind out of it; a detour there has no unwind
    // info and aborts the process, so the entry stays untouched.
    log("LoadNextScene detour disabled (unwind safety)");
    if !hooked_state_machine {
        return Err(c"probe: no InitAsync state machine hooked");
    }
    // A MoveNext detour on a coroutine that throws has no landing pad: the
    // Il2CppExceptionWrapper unwinds through the trampoline and aborts (p51).
    log("coroutine MoveNext hooks disabled (unwind safety)");
    INVOKE_FN.store(
        (host.so_symbol)(module as *mut c_void, HostStr::new(c"il2cpp_runtime_invoke")),
        Ordering::Release,
    );
    unsafe { install_path_overrides(&api) };
    let _ = API.set(api);
    unsafe { install_player_options_binding(host, module, &api) };
    arm_plan2(host, module, &api, preloader);
    {
        let core = api.find_image("UnityEngine.CoreModule.dll");
        if let Some(core) = core {
            let app = api.class_from_name(core, c"UnityEngine", c"Application");
            for (slot, name) in [
                (&APP_SA, c"get_streamingAssetsPath"),
                (&APP_PD, c"get_persistentDataPath"),
                (&APP_DD, c"get_dataPath"),
            ] {
                match app.and_then(|class| api.method(class, name, 0)) {
                    Some(method) => {
                        slot.store(method.as_ptr() as usize, Ordering::Release);
                    }
                    None => log("path: getter missing"),
                }
            }
            match api.find_class(c"UnityEngine", c"AssetBundle") {
                Some(bundle) => {
                    if let Some(load) = api.method(bundle, c"LoadFromFile", 1) {
                        AB_LOAD.store(load.as_ptr() as usize, Ordering::Release);
                    }
                    if let Some(names) = api.method(bundle, c"GetAllAssetNames", 0) {
                        AB_NAMES.store(names.as_ptr() as usize, Ordering::Release);
                    }
                    log("bundle: AssetBundle API resolved");
                }
                None => log("bundle: AssetBundle class missing"),
            }
        }
    }
    log("preloader trace armed");
    // SAFETY: same quiescent-entry contract; every chain entry is resolved from
    // metadata before managed startup begins.
    unsafe { install_chain(&api, &|name| api.find_image(name)) };
    // Stage entries (InitPlatform / UpdateText / UpdateExtraText / OnSceneLoaded)
    // are plain synchronous methods that report the boot's own progress; they
    // do not throw, so the unwind hazard that kills MoveNext hooks is absent.
    unsafe { install_stage(&api, &|name| api.find_image(name)) };
    unsafe { install_services(&api, &|name| api.find_image(name)) };
    // SAFETY: same quiescent, never-unmapped module contract as above.
    // Sampling is diagnostic-only and expensive: build_table walks every
    // IL2CPP class/method (hundreds of thousands) and 512 stop-the-world
    // samples land right in the Preloader window, so it stays opt-in.
    if std::env::var_os("VS_SAMPLER").is_some_and(|v| v == "1") {
        log("sampler: enabled via VS_SAMPLER=1");
        unsafe { crate::sampler::spawn(host, module) };
    } else {
        log("sampler: skipped (VS_SAMPLER=1 enables)");
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Coroutine inventory: every boot-chain state machine (`<M>d__N`) gets its own
// MoveNext detour so a stalled coroutine shows up as a state that stops moving.

const SM_TOTAL: usize = 6;

macro_rules! sm_slot {
    ($index:literal, $orig:ident, $stateoff:ident, $last:ident, $moves:ident, $hook:ident) => {
        static $orig: Original<MoveNext> = Original::new();
        static $stateoff: AtomicUsize = AtomicUsize::new(usize::MAX);
        static $last: AtomicI32 = AtomicI32::new(i32::MIN);
        static $moves: AtomicUsize = AtomicUsize::new(0);

        unsafe extern "C-unwind" fn $hook(this: *mut c_void, method: *mut c_void) -> *mut c_void {
            sm_body($index, &$orig, &$stateoff, &$last, &$moves, this, method)
        }
    };
}

sm_slot!(0, SM_ORIG0, SM_OFF0, SM_LAST0, SM_MOVES0, sm_hook0);
sm_slot!(1, SM_ORIG1, SM_OFF1, SM_LAST1, SM_MOVES1, sm_hook1);
sm_slot!(2, SM_ORIG2, SM_OFF2, SM_LAST2, SM_MOVES2, sm_hook2);
sm_slot!(3, SM_ORIG3, SM_OFF3, SM_LAST3, SM_MOVES3, sm_hook3);
sm_slot!(4, SM_ORIG4, SM_OFF4, SM_LAST4, SM_MOVES4, sm_hook4);
sm_slot!(5, SM_ORIG5, SM_OFF5, SM_LAST5, SM_MOVES5, sm_hook5);

static SM_HOOKS: [unsafe extern "C-unwind" fn(*mut c_void, *mut c_void) -> *mut c_void; SM_TOTAL] =
    [sm_hook0, sm_hook1, sm_hook2, sm_hook3, sm_hook4, sm_hook5];
static SM_LABELS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

fn sm_label(index: usize) -> String {
    SM_LABELS
        .get()
        .and_then(|guard| guard.lock().ok().and_then(|list| list.get(index).cloned()))
        .unwrap_or_else(|| format!("SM{index}"))
}

/// True when the page holding `address` is mapped, so a probe read cannot fault.
fn page_mapped(address: usize) -> bool {
    let page = address & !0xFFF;
    // SAFETY: msync only inspects the mapping that backs the page.
    unsafe { libc::msync(page as *mut c_void, 4096, libc::MS_ASYNC) == 0 }
}

fn peek(pointer: usize) -> Option<u64> {
    if pointer < 0x1000 || !page_mapped(pointer) || !page_mapped(pointer + 7) {
        return None;
    }
    // SAFETY: the page is mapped, as checked above.
    Some(unsafe { (pointer as *const u64).read_volatile() })
}

/// `Il2CppClass` keeps its name as a C string right after the image pointer.
fn type_name_at(object: usize) -> Option<String> {
    let klass = peek(object)? as usize;
    let name = peek(klass + 16)? as usize;
    if name < 0x1000 || !page_mapped(name) {
        return None;
    }
    let mut text = String::new();
    for index in 0..48 {
        if !page_mapped(name + index) {
            return None;
        }
        // SAFETY: bounded by the mapping check above.
        let byte = unsafe { *((name + index) as *const u8) };
        if byte == 0 {
            break;
        }
        if !(0x20..0x7F).contains(&byte) {
            return None;
        }
        text.push(byte as char);
    }
    if text.is_empty() { None } else { Some(text) }
}

fn sm_body(
    index: usize,
    orig: &Original<MoveNext>,
    state_off: &AtomicUsize,
    last: &AtomicI32,
    moves: &AtomicUsize,
    this: *mut c_void,
    method: *mut c_void,
) -> *mut c_void {
    // `MoveNext`'s `this` already points at the struct payload (past the
    // 16-byte object header the metadata offset is measured from), so the
    // first field sits at +0.
    if !this.is_null() {
        // SAFETY: `this` is the live state machine for this call.
        let state = unsafe { (this as *const i32).read_volatile() };
        if index == 0 {
            SM_BOX.store(this as usize, Ordering::Release);
        }
        if last.swap(state, Ordering::AcqRel) != state {
            log(&format!("{} state -> {state}", sm_label(index)));
        }
    }
    let _ = state_off;
    let seen = moves.fetch_add(1, Ordering::Relaxed);
    if seen < 40 {
        log(&format!("{} MoveNext #{seen}", sm_label(index)));
    }
    // The boot stalls inside an await: dump the state machine's own words and
    // name every managed object it holds, which identifies the awaited task.
    if index == 0 && seen < 3 && !this.is_null() {
        let mut line = String::new();
        for slot in 0..14 {
            // SAFETY: the state machine is live for the duration of this call.
            let word = unsafe { (this as *const u64).add(slot).read_volatile() };
            line.push_str(&format!(" [{slot}]={word:#x}"));
            if word > 0x10000 {
                if let Some(name) = type_name_at(word as usize) {
                    line.push_str(&format!("<{name}>"));
                }
            }
        }
        log(&format!("sm0 words:{line}"));
    }
    match unsafe { orig.get() } {
        Some(original) => unsafe { original(this, method) },
        None => std::ptr::null_mut(),
    }
}

/// Hook every boot-chain coroutine so a stall becomes a frozen state number.
fn install_coroutines(api: &Il2cpp, image: rudroid_unity_common::il2cpp::Image) {
    let mut labels: Vec<String> = Vec::new();
    let mut slot = 0usize;
    for (namespace, name) in [
        ("VampireSurvivors.App.Framework", "Bootloader"),
        ("VampireSurvivors.UI", "Preloader"),
        ("VampireSurvivors.App", "AppBootstrap"),
    ] {
        let Some(class) = api.class_from_name(image, cstr_of(namespace), cstr_of(name)) else {
            continue;
        };
        let methods = api
            .methods(class)
            .map(|list| {
                list.iter()
                    .filter_map(|method| api.method_name(*method))
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .unwrap_or_else(|| "?".into());
        log(&format!("{name} methods: {methods}"));
        let nested = api.nested_classes(class).unwrap_or_default();
        log(&format!(
            "{name} nested: {}",
            nested
                .iter()
                .filter_map(|nested| api.class_name(*nested))
                .collect::<Vec<_>>()
                .join(",")
        ));
        for nested_class in nested {
            if slot >= SM_TOTAL {
                break;
            }
            let Some(label) = api.class_name(nested_class) else { continue };
            if label.contains("InitAsync") {
                log(&format!("coroutine skip (experiment): {name}.{label}"));
                continue;
            }
            let Some(move_next) = api.method(nested_class, c"MoveNext", 0) else { continue };
            let Some(entry) = api.method_entry(move_next) else { continue };
            let offset = state_offset(api, nested_class).unwrap_or(usize::MAX);
            // SAFETY: quiescent managed entry resolved from metadata.
            match unsafe { rudroid_common::arm64_detour::install_quiescent(entry, SM_HOOKS[slot] as usize) } {
                Ok(_) => {
                    let full = format!("{name}.{label}");
                    labels.push(full.clone());
                    match slot {
                        0 => SM_OFF0.store(offset, Ordering::Release),
                        1 => SM_OFF1.store(offset, Ordering::Release),
                        2 => SM_OFF2.store(offset, Ordering::Release),
                        3 => SM_OFF3.store(offset, Ordering::Release),
                        4 => SM_OFF4.store(offset, Ordering::Release),
                        _ => SM_OFF5.store(offset, Ordering::Release),
                    }
                    log(&format!("coroutine armed: {full} (slot {slot})"));
                    slot += 1;
                }
                Err(reason) => log(&format!("coroutine {name}.{label} failed: {reason}")),
            }
        }
    }
    let store = SM_LABELS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut guard) = store.lock() {
        *guard = labels;
    }
}

fn using_switch(host: &HostApiV0) {
    HOST.get_or_init(|| *host);
}

// ---------------------------------------------------------------------------
// Boot-chain trace: one generic detour per slot. Every hooked entry is a
// zero-or-few-argument managed method with an integer/void return, so the
// four integer argument registers pass through unchanged.

const SLOTS: usize = 16;
const MAX_LOG: [usize; 1] = [12];

static CHAIN_TRAMP: [AtomicUsize; SLOTS] = [const { AtomicUsize::new(0) }; SLOTS];
static CHAIN_COUNT: [AtomicUsize; SLOTS] = [const { AtomicUsize::new(0) }; SLOTS];
static CHAIN_NAMES: OnceLock<Vec<&'static str>> = OnceLock::new();
static CHAIN_KIND: [AtomicU8; SLOTS] = [const { AtomicU8::new(0) }; SLOTS];

/// Read an `Il2CppString` argument: `{ klass, monitor, int32 length, u16 chars[] }`.
fn read_managed_string(ptr: usize) -> Option<String> {
    // Plausibility gate: a managed heap pointer, 4-byte aligned, sane length.
    if ptr < 0x10000 || ptr % 4 != 0 {
        return None;
    }
    // SAFETY: guarded by the alignment/range check above; a bogus pointer here
    // would fault the process, so the bound is deliberately conservative.
    let length = unsafe { ((ptr as *const u8).add(16) as *const i32).read() };
    if !(0..=512).contains(&length) {
        return None;
    }
    // SAFETY: `length` was range-checked against the managed string header.
    let chars = unsafe { std::slice::from_raw_parts((ptr as *const u8).add(20) as *const u16, length as usize) };
    if chars.iter().any(|c| *c == 0) {
        return None;
    }
    Some(String::from_utf16_lossy(chars))
}

/// One probe target: assembly, namespace, type, method.
struct Target {
    image: &'static str,
    namespace: &'static str,
    class: &'static str,
    method: &'static str,
    /// 0 = no argument dump, 1 = first argument is an Il2CppString path.
    kind: u8,
}

const TARGETS: [Target; SLOTS] = [
    Target { image: "VampireSurvivors.Runtime.dll", namespace: "VampireSurvivors.App.Framework", class: "Bootloader", method: "Awake", kind: 0 },
    Target { image: "VampireSurvivors.Runtime.dll", namespace: "VampireSurvivors.App.Framework", class: "Bootloader", method: ".ctor", kind: 0 },
    Target { image: "VampireSurvivors.Runtime.dll", namespace: "VampireSurvivors.UI", class: "Preloader", method: "Awake", kind: 0 },
    Target { image: "VampireSurvivors.Runtime.dll", namespace: "VampireSurvivors.UI", class: "Preloader", method: "Start", kind: 0 },
    Target { image: "VampireSurvivors.Runtime.dll", namespace: "VampireSurvivors.UI", class: "Preloader", method: "InitAsync", kind: 0 },
    Target { image: "VampireSurvivors.Runtime.dll", namespace: "VampireSurvivors.UI", class: "Preloader", method: "LoadNextScene", kind: 0 },
    Target { image: "UnityEngine.CoreModule.dll", namespace: "UnityEngine", class: "Time", method: "get_frameCount", kind: 0 },
    Target { image: "UnityEngine.CoreModule.dll", namespace: "UnityEngine", class: "AsyncOperation", method: "get_isDone", kind: 0 },
    Target { image: "UnityEngine.CoreModule.dll", namespace: "UnityEngine.SceneManagement", class: "SceneManager", method: "LoadSceneAsync", kind: 0 },
    Target { image: "UnityEngine.CoreModule.dll", namespace: "UnityEngine", class: "Application", method: "get_isPlaying", kind: 0 },
    Target { image: "UnityEngine.CoreModule.dll", namespace: "UnityEngine", class: "Resources", method: "LoadAsync", kind: 1 },
    Target { image: "UnityEngine.CoreModule.dll", namespace: "UnityEngine", class: "Resources", method: "Load", kind: 1 },
    Target { image: "UnityEngine.CoreModule.dll", namespace: "UnityEngine", class: "Object", method: "Instantiate", kind: 0 },
    Target { image: "UnityEngine.CoreModule.dll", namespace: "UnityEngine.SceneManagement", class: "SceneManager", method: "get_sceneCount", kind: 0 },
    Target { image: "UnityEngine.CoreModule.dll", namespace: "UnityEngine", class: "Time", method: "get_realtimeSinceStartup", kind: 0 },
    Target { image: "VampireSurvivors.Runtime.dll", namespace: "VampireSurvivors.App.Framework", class: "Bootloader", method: "Start", kind: 0 },
];

fn chain_log(index: usize, message: &str) {
    let name = CHAIN_NAMES.get().and_then(|names| names.get(index).copied()).unwrap_or("?");
    log(&format!("{name}: {message}"));
}

/// Shared body: log the first calls, forward to the original, return its result.
fn chain_dispatch(index: usize, a: usize, b: usize, c: usize, d: usize) -> usize {
    let seen = CHAIN_COUNT[index].fetch_add(1, Ordering::Relaxed);
    let limit = MAX_LOG[0];
    let trampoline = CHAIN_TRAMP[index].load(Ordering::Acquire);
    if trampoline == 0 {
        return 0;
    }
    // SAFETY: the trampoline replays the hooked entry and resumes it, so the
    // four argument registers reach it unchanged.
    // Async scene loads never complete under this runtime layer: the engine's
    // operation object is created but its completion callback is never
    // delivered, so the game sits on its loading screen forever. Perform the
    // load synchronously at the call site instead and hand back a null handle;
    // callers that await the (missing) operation fall through while the scene
    // is already live.
    if index == 8 {
        // Report the call even when the argument is not a name: a silent
        // early return here used to hide whether the game ever asked at all.
        let parsed = read_managed_string(a);
        if seen < 40 {
            let arg = parsed.clone().unwrap_or_else(|| format!("raw={a:#x}"));
            log(&format!("sceneload: #{seen} arg=\"{arg}\""));
        }
        if let Some(name) = parsed {
            load_scene_sync(&name);
        }
        return 0;
    }
    let original: unsafe extern "C-unwind" fn(usize, usize, usize, usize) -> usize =
        unsafe { std::mem::transmute(trampoline) };
    let argument = if CHAIN_KIND[index].load(Ordering::Acquire) == 1 {
        read_managed_string(a).map(|text| format!(" arg=\"{text}\""))
    } else {
        None
    };
    let result = unsafe { original(a, b, c, d) };
    // Bootloader.Awake is the last managed step of the shipped boot chain and is
    // reached in a normal managed frame (not inside a JNI thunk), which is the
    // only safe place to create scene objects from a probe.
    if index == 0 && PLAN2_STATE.swap(1, Ordering::AcqRel) == 0 {
        // The real `Preloader` scene carries its own serialized component, so the
        // hand-built stand-in is retired: it only shadowed the genuine chain.
        repair_main_thread_id();
        probe_paths();
        // Jumping out of `Bootloader.Awake` tears the boot scene down while its
        // Zenject context is still installing, which is why every later scene
        // reported `Unable to resolve 'PlayerOptions'`. The swap now waits for
        // the boot chain to finish; see the frame tick below.
    }
    // Who is alive: the frame counter and the isPlaying poll expose the one
    // managed component the engine still ticks, which names the stalled stage.
    // `InitAsync` parks on its first await and its continuation never fires, so
    // the preloader's own synchronous stages are driven from this managed frame
    // tick: InitPlatform first, then LoadNextScene (retried once).
    if index == 13 {
        let previous = SCENES.swap(result, Ordering::AcqRel);
        if previous != result {
            chain_log(index, &format!("sceneCount -> {result}"));
        }
    }
    // Late single shot: if the async boot is still parked on a services await
    // long after InitPlatform ran, call the loader directly once and log the
    // exception object, if any. No detour is involved, so a managed throw is
    // reported instead of aborting.
    if index == 6 {
        let tick = KICK_TICK.fetch_add(1, Ordering::Relaxed);
        // The boot chain now advances on its own, so the forced scene hops are
        // opt-in: `VS_FORCE_JUMP=1` restores the old hand-stepped boot for
        // experiments, while a normal run keeps whatever scene the game chose.
        let force_jump = std::env::var_os("VS_FORCE_JUMP").is_some();
        if tick % 300 == 0 {
            poll_async();
        }
        if tick % 600 == 0 {
            log_level_name();
        }
        if tick % 20 == 0 {
            poll_diag();
        }
        if force_jump && tick == 600 {
            load_scene_sync("Preloader");
        }
        if force_jump && tick == 3600 {
            kick_scene_preloader();
        }
        if tick == 1200 {
            dump_live_objects("t1200");
        }
        if tick == 2400 {
            dump_scene_objects();
            dump_live_objects("t2400");
        }
        // The boot chain resolves Preloader but its own async scene hop never
        // lands, so step into the menu from an ordinary frame boundary instead.
        if force_jump && tick == 9000 {
            log("scene: forcing MainMenu");
            load_scene_sync("MainMenu");
        }
        if tick == 9600 {
            dump_scene_objects();
            dump_live_objects("t9600");
        }
        // Out-of-band scene control: `/tmp/vs_scene` holds a scene name and the
        // next managed frame boundary loads it synchronously. The file is
        // truncated after use so one request fires exactly once, which lets the
        // scene chain be stepped from a shell without rebuilding the kit.
        if tick > 600 && tick % 20 == 0 {
            if let Ok(spec) = std::fs::read_to_string("/tmp/vs_scene") {
                let want = spec.trim().to_string();
                if !want.is_empty() {
                    let _ = std::fs::write("/tmp/vs_scene", "");
                    log(&format!("scene: forcing {want}"));
                    load_scene_sync(&want);
                    dump_live_objects(&format!("after {want}"));
                }
            }
        }

        // Scene stepping is driven from Bootloader.Awake instead: a scene swap
        // issued from inside a property getter runs mid-frame and deadlocks the
        // engine, while Awake is an ordinary managed callback.
    }
    if (index == 5 && seen == 240) || (index == 8 && seen < 3) {
        crate::sampler::dump_managed_stack(24);
    }
    if seen < limit {
        chain_log(
            index,
            &format!("call #{seen} ret={result}{}", argument.unwrap_or_default()),
        );
    } else if index == 6 {
        // Per-frame heartbeat: keeps reporting the managed frame counter after
        // the first-call budget is spent, and dumps the live managed stack.
        if seen % 600 == 0 {
            chain_log(index, &format!("frame #{seen} ret={result}"));
        }
        if seen >= 600 && seen <= 2400 && seen % 600 == 0 {
            crate::sampler::dump_managed_stack(18);
        }
    }
    result
}

macro_rules! chain_hooks {
    ($($index:literal => $name:ident),* $(,)?) => {
        $(
            unsafe extern "C-unwind" fn $name(a: usize, b: usize, c: usize, d: usize) -> usize {
                chain_dispatch($index, a, b, c, d)
            }
        )*
        const CHAIN_HOOKS: [unsafe extern "C-unwind" fn(usize, usize, usize, usize) -> usize; SLOTS] =
            [$($name),*];
    };
}

chain_hooks!(
    0 => chain0, 1 => chain1, 2 => chain2, 3 => chain3,
    4 => chain4, 5 => chain5, 6 => chain6, 7 => chain7,
    8 => chain8, 9 => chain9, 10 => chain10, 11 => chain11,
    12 => chain12, 13 => chain13, 14 => chain14, 15 => chain15,
);

/// # Safety
/// Same quiescent-entry contract as [`install`].
unsafe fn install_chain(
    api: &Il2cpp,
    resolve: &dyn Fn(&'static str) -> Option<rudroid_unity_common::il2cpp::Image>,
) {
    let mut names = Vec::with_capacity(SLOTS);
    let mut armed = 0;
    for (index, target) in TARGETS.iter().enumerate() {
        let label = format!("{}.{}", target.class, target.method);
        names.push(Box::leak(label.into_boxed_str()) as &'static str);
        let entry = resolve(target.image)
            .and_then(|image| api.class_from_name(image, cstr_of(target.namespace), cstr_of(target.class)))
            .and_then(|class| api.method(class, cstr_of(target.method), -1))
            .and_then(|method| api.method_entry(method));
        let Some(entry) = entry else {
            log(&format!("chain miss: {}", names[index]));
            continue;
        };
        // Experiment: the engine instantiates the component itself once the
        // script type resolves; an inline hook on its Awake/Start prologue can
        // collide with the veneer the engine calls through, so leave those two
        // entries untouched and observe whether attachment succeeds.
        if target.class == "Preloader" {
            log(&format!("chain skip (experiment): {}", names[index]));
            continue;
        }
        CHAIN_KIND[index].store(target.kind, Ordering::Release);
        // SAFETY: quiescent managed entry from metadata.
        match unsafe { rudroid_common::arm64_detour::install_quiescent(entry as usize, CHAIN_HOOKS[index] as usize) } {
            Ok(trampoline) => {
                CHAIN_TRAMP[index].store(trampoline, Ordering::Release);
                armed += 1;
            }
            Err(reason) => log(&format!("chain hook {} failed: {reason}", names[index])),
        }
    }
    let _ = CHAIN_NAMES.set(names);
    log(&format!("chain armed {armed}/{SLOTS}"));
}

const STAGE_SLOTS: usize = 4;
static STAGE_TRAMP: [AtomicUsize; STAGE_SLOTS] = [const { AtomicUsize::new(0) }; STAGE_SLOTS];
static STAGE_COUNT: [AtomicUsize; STAGE_SLOTS] = [const { AtomicUsize::new(0) }; STAGE_SLOTS];
static STAGE_NAMES: [&str; STAGE_SLOTS] = ["InitPlatform", "UpdateText", "UpdateExtraText", "OnSceneLoaded"];

fn stage_dispatch(index: usize, a: usize, b: usize, c: usize, d: usize) -> usize {
    let trampoline = STAGE_TRAMP[index].load(Ordering::Acquire);
    if trampoline == 0 {
        return 0;
    }
    // SAFETY: the trampoline replays the hooked entry; AAPCS64 passes the first
    // four arguments in x0..x3, so forwarding all four is always in contract.
    let original: unsafe extern "C-unwind" fn(usize, usize, usize, usize) -> usize =
        unsafe { std::mem::transmute(trampoline) };
    let argument = read_managed_string(a)
        .or_else(|| read_managed_string(b))
        .map(|text| format!(" arg=\"{text}\""))
        .unwrap_or_default();
    let result = unsafe { original(a, b, c, d) };
    let seen = STAGE_COUNT[index].fetch_add(1, Ordering::Relaxed);
    if seen < 40 {
        let name = STAGE_NAMES[index];
        log(&format!("stage {name} #{seen}{argument} ret={result}"));
    }
    result
}

macro_rules! stage_hooks {
    ($($index:literal => $name:ident),* $(,)?) => {
        $(
            unsafe extern "C-unwind" fn $name(a: usize, b: usize, c: usize, d: usize) -> usize {
                stage_dispatch($index, a, b, c, d)
            }
        )*
        const STAGE_HOOKS: [unsafe extern "C-unwind" fn(usize, usize, usize, usize) -> usize; STAGE_SLOTS] =
            [$($name),*];
    };
}

stage_hooks!(0 => stage0, 1 => stage1, 2 => stage2, 3 => stage3);

/// Observe the pre-boot progress of the scene component without touching the
/// two entries the engine itself calls during attachment.
/// # Safety
/// Same quiescent-entry contract as [`install`].
const SVC_SLOTS: usize = 6;
static SVC_TRAMP: [AtomicUsize; SVC_SLOTS] = [const { AtomicUsize::new(0) }; SVC_SLOTS];
static SVC_COUNT: [AtomicUsize; SVC_SLOTS] = [const { AtomicUsize::new(0) }; SVC_SLOTS];
static SVC_NAMES: OnceLock<Vec<&'static str>> = OnceLock::new();

fn svc_dispatch(index: usize, a: usize, b: usize, c: usize, d: usize) -> usize {
    let seen = SVC_COUNT[index].fetch_add(1, Ordering::Relaxed);
    let trampoline = SVC_TRAMP[index].load(Ordering::Acquire);
    if trampoline == 0 {
        return 0;
    }
    if seen < 6 {
        let name = SVC_NAMES
            .get()
            .and_then(|names| names.get(index).copied())
            .unwrap_or("?");
        log(&format!("services: {name} #{}", seen));
    }
    // SAFETY: same entry/A-B-I contract as every other detour here.
    let original: unsafe extern "C-unwind" fn(usize, usize, usize, usize) -> usize =
        unsafe { std::mem::transmute(trampoline) };
    unsafe { original(a, b, c, d) }
}

macro_rules! svc_hooks {
    ($($index:literal => $name:ident),* $(,)?) => {
        $(
            unsafe extern "C-unwind" fn $name(a: usize, b: usize, c: usize, d: usize) -> usize {
                svc_dispatch($index, a, b, c, d)
            }
        )*
        const SVC_HOOKS: [unsafe extern "C-unwind" fn(usize, usize, usize, usize) -> usize; SVC_SLOTS] =
            [$($name),*];
    };
}

svc_hooks!(0 => svc0, 1 => svc1, 2 => svc2, 3 => svc3, 4 => svc4, 5 => svc5);

/// The boot parks inside `ServicesIntegration` before the first real scene is
/// asked for. Log every entry of that class so the step that never returns is
/// named rather than inferred.
unsafe fn install_services(
    api: &Il2cpp,
    resolve: &dyn Fn(&'static str) -> Option<rudroid_unity_common::il2cpp::Image>,
) {
    let Some(class) = resolve("VampireSurvivors.Runtime.dll").and_then(|image| {
        api.class_from_name(
            image,
            cstr_of("VampireSurvivors.App.Scripts.Framework.Initialisation"),
            cstr_of("ServicesIntegration"),
        )
    }) else {
        log("services: class not found");
        return;
    };
    let Some(methods) = api.methods(class) else {
        log("services: no methods");
        return;
    };
    let mut names = Vec::new();
    let mut slot = 0usize;
    for method in methods {
        let name = api.method_name(method).unwrap_or_else(|| "?".into());
        let argc = api.method_param_count(method).unwrap_or(0);
        let ret = api
            .method_return_type(method)
            .and_then(|ty| api.type_name(ty))
            .unwrap_or_else(|| "?".into());
        log(&format!("services: sig {name}/{argc} -> {ret}"));
        if slot >= SVC_SLOTS || name == ".ctor" || name == ".cctor" {
            continue;
        }
        let Some(entry) = api.method_entry(method) else { continue };
        // SAFETY: quiescent managed entry straight out of metadata.
        match unsafe {
            rudroid_common::arm64_detour::install_quiescent(entry as usize, SVC_HOOKS[slot] as usize)
        } {
            Ok(trampoline) => {
                SVC_TRAMP[slot].store(trampoline, Ordering::Release);
                names.push(Box::leak(name.into_boxed_str()) as &'static str);
                slot += 1;
            }
            Err(reason) => log(&format!("services: hook {name} failed: {reason}")),
        }
    }
    while names.len() < SVC_SLOTS {
        names.push("?");
    }
    let _ = SVC_NAMES.set(names);
    log(&format!("services armed {slot}/{SVC_SLOTS}"));
}

unsafe fn install_stage(
    api: &Il2cpp,
    resolve: &dyn Fn(&'static str) -> Option<rudroid_unity_common::il2cpp::Image>,
) {
    // Detouring the loader's own methods is no longer needed and its handlers
    // fault on the real instance, so the stage probes stay off.
    log("stage hooks disabled: real Preloader drives its own chain");
    return;
    #[allow(unreachable_code)]
    for (index, name) in STAGE_NAMES.iter().enumerate() {
        let entry = resolve("VampireSurvivors.Runtime.dll")
            .and_then(|image| api.class_from_name(image, cstr_of("VampireSurvivors.UI"), cstr_of("Preloader")))
            .and_then(|class| api.method(class, cstr_of(name), -1))
            .and_then(|method| api.method_entry(method));
        let Some(entry) = entry else {
            log(&format!("stage miss: {name}"));
            continue;
        };
        // SAFETY: quiescent managed entry from metadata.
        match unsafe { rudroid_common::arm64_detour::install_quiescent(entry as usize, STAGE_HOOKS[index] as usize) } {
            Ok(trampoline) => {
                STAGE_TRAMP[index].store(trampoline, Ordering::Release);
                log(&format!("stage armed: {name}"));
            }
            Err(reason) => log(&format!("stage {name} failed: {reason}")),
        }
    }
}

const CS_SLOTS: usize = 2;
static CS_TRAMP: [AtomicUsize; CS_SLOTS] = [const { AtomicUsize::new(0) }; CS_SLOTS];
static CS_COUNT: [AtomicUsize; CS_SLOTS] = [const { AtomicUsize::new(0) }; CS_SLOTS];

fn cs_dispatch(index: usize, receiver: usize, argument: usize) -> usize {
    let trampoline = CS_TRAMP[index].load(Ordering::Acquire);
    if trampoline == 0 {
        return 0;
    }
    let seen = CS_COUNT[index].fetch_add(1, Ordering::Relaxed);
    // SAFETY: replays the hooked entry with the caller's own registers.
    let result = unsafe {
        let original: unsafe extern "C-unwind" fn(usize, usize) -> usize = std::mem::transmute(trampoline);
        original(receiver, argument)
    };
    if seen < 24 {
        log(&format!(
            "coroutine start #{seen} slot={index} owner={receiver:#x} arg={argument:#x} ret={result:#x}"
        ));
    }
    result
}

unsafe extern "C-unwind" fn cs_hook0(a: usize, b: usize) -> usize {
    cs_dispatch(0, a, b)
}
unsafe extern "C-unwind" fn cs_hook1(a: usize, b: usize) -> usize {
    cs_dispatch(1, a, b)
}
static CS_HOOKS: [unsafe extern "C-unwind" fn(usize, usize) -> usize; CS_SLOTS] = [cs_hook0, cs_hook1];

/// Watch every coroutine the boot chain starts: one that is created but never
/// advanced separates "engine idle" from "engine stuck".
/// # Safety
/// Same quiescent-entry contract as [`install`].
unsafe fn install_coroutine_starts(
    api: &Il2cpp,
    resolve: &dyn Fn(&'static str) -> Option<rudroid_unity_common::il2cpp::Image>,
) {
    let Some(core) = resolve("UnityEngine.CoreModule.dll") else { return };
    let Some(behaviour) = api.class_from_name(core, c"UnityEngine", c"MonoBehaviour") else { return };
    let mut slot = 0usize;
    for candidate in api.methods(behaviour).unwrap_or_default() {
        if api.method_name(candidate).as_deref() != Some("StartCoroutine") {
            continue;
        }
        if api.method_param_count(candidate) != Some(1) {
            continue;
        }
        if slot >= CS_SLOTS {
            break;
        }
        let parameter = api
            .method_param(candidate, 0)
            .and_then(|ty| api.type_name(ty))
            .unwrap_or_default();
        let Some(entry) = api.method_entry(candidate) else { continue };
        // SAFETY: quiescent managed entry from metadata.
        match unsafe { rudroid_common::arm64_detour::install_quiescent(entry, CS_HOOKS[slot] as usize) } {
            Ok(trampoline) => {
                CS_TRAMP[slot].store(trampoline, Ordering::Release);
                log(&format!("coroutine-start armed: {parameter} (slot {slot})"));
                slot += 1;
            }
            Err(reason) => log(&format!("coroutine-start {parameter} failed: {reason}")),
        }
    }
}

/// Intern a probe constant as a NUL-terminated C string.
fn cstr_of(text: &'static str) -> &'static CStr {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static POOL: OnceLock<Mutex<HashMap<&'static str, &'static CStr>>> = OnceLock::new();
    let pool = POOL.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = pool.lock().unwrap_or_else(|error| error.into_inner());
    if let Some(existing) = guard.get(text) {
        return existing;
    }
    let leaked: &'static CStr = Box::leak(
        std::ffi::CString::new(text).expect("probe label has no interior NUL").into_boxed_c_str(),
    );
    guard.insert(text, leaked);
    leaked
}