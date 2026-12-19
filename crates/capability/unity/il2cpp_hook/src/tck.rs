//! INPUT: private logical gamepad state, configured Unity control identifiers.
//! OUTPUT: Unity pointer transitions on mapped controls, without Android pad events.
//! POS: Touch Controls Kit adapter on the Unity player thread. Never disable
//! the TCK object itself. A control number does not identify a gameplay action.
#![deny(unsafe_op_in_unsafe_fn)]
use rudroid_common::{host_api::HostApiV0, registry::RudroidModuleEvent, ModuleKind};
use rudroid_unity_common::{
    il2cpp::{CheckedMethod, Class, Field, GcHandles, Il2cpp, ManagedArg, Type},
    unity_objects::BehaviourPruner,
};
use std::{
    ffi::c_void,
    sync::{
        atomic::{AtomicUsize, Ordering},
        OnceLock,
    },
};
type R<T> = Result<T, &'static str>;
struct Mapping {
    buttons: [Option<String>; 15],
    stick: Option<String>,
    hide: bool,
}
impl Mapping {
    fn read(host: &HostApiV0) -> Self {
        let get = |name: &str| {
            let user = std::ffi::CString::new(format!("input.tck.overrides.{name}")).ok()?;
            if let Some(target) = host.config_string(&user, 512).filter(|s| !s.is_empty()) {
                return Some(target);
            }
            let key = std::ffi::CString::new(format!("input.tck.mapping.{name}")).ok()?;
            host.config_string(&key, 512)
        };
        Self {
            buttons: rudroid_common::pad::BUTTONS.map(get),
            stick: get("left_stick")
                .or_else(|| Some("joystick 1 analog 0".into()))
                .filter(|s| !s.is_empty()),
            hide: host.config_bool(c"input.hide_virtual_controls", true),
        }
    }
    fn bit(&self, name: &str) -> usize {
        if name.is_empty() {
            return 0;
        }
        let mut mask = 0;
        let default = mapped_bit(name);
        for (index, target) in self.buttons.iter().enumerate() {
            let bit = 1 << index;
            if target.as_deref().map_or(default == bit, |id| id == name) {
                mask |= bit;
            }
        }
        mask
    }
}
static API: OnceLock<(Il2cpp, HostApiV0, Mapping)> = OnceLock::new();
static FOCUS_AT: AtomicUsize = AtomicUsize::new(0);
static FRAME: AtomicUsize = AtomicUsize::new(0);
pub(super) fn arm(host: &HostApiV0, base: usize) {
    if base == 0 {
        return;
    }
    // SAFETY: configured::apply runs after successful init of the pinned module.
    let Ok(api) = (unsafe { Il2cpp::bind(base, host.so_symbol, &[]) }) else {
        return;
    };
    if API.set((api, *host, Mapping::read(host))).is_ok() {
        host.on_module_loaded(ModuleKind::UnityFrame, frame, std::ptr::null_mut());
    }
}
extern "C" fn frame(_: Option<&RudroidModuleEvent>, _: *mut c_void) {
    let n = FRAME.fetch_add(1, Ordering::Relaxed);
    static LAST: AtomicUsize = AtomicUsize::new(0);
    static READY: AtomicUsize = AtomicUsize::new(0);
    let Some((api, host, map)) = API.get() else {
        return;
    };
    static PAD: OnceLock<&rudroid_common::host_api::PadButtonsV1> = OnceLock::new();
    if PAD.get().is_none() && n % 90 == 0 {
        if let Some(service) = host.query_service_typed() {
            let _ = PAD.set(service);
        }
    }
    let Some(pad) = PAD.get() else {
        if n == 90 {
            rudroid_common::diagnostic!("[TCK] pad unavailable")
        }
        return;
    };
    if n != 0 && FOCUS_AT.load(Ordering::Relaxed) == n {
        METHODS.with(|cache| {
            if let Some(Ok(methods)) = cache.get() {
                // SAFETY: player thread, verified static getter, frame-local event system root.
                if let Ok(Some(es)) =
                    unsafe { api.invoke_checked(&methods.current, None, &[], &methods.gc) }
                {
                    let _ = focus(api, &es, &methods.gc);
                }
            }
        });
    }
    let bits = (pad.read)() as usize;
    static XY: AtomicUsize = AtomicUsize::new(0);
    let xy = if map.stick.is_some() {
        (pad.left_stick)() as usize
    } else {
        0
    };
    let prev = LAST.load(Ordering::Relaxed);
    let moved = xy != XY.load(Ordering::Relaxed);
    let first = READY.load(Ordering::Relaxed) == 0;
    if first {
        if (n % 90 != 0 || n > 3600) && bits == prev {
            return;
        }
    } else if prev == bits && !moved {
        return;
    }
    LAST.store(bits, Ordering::Relaxed);
    match scan(
        api,
        map,
        first,
        bits,
        if first { 0 } else { prev },
        xy,
        moved,
    ) {
        Ok(true) => {
            READY.store(1, Ordering::Relaxed);
            XY.store(xy, Ordering::Relaxed);
        }
        Ok(false) => READY.store(0, Ordering::Relaxed),
        Err(e) => {
            READY.store(0, Ordering::Relaxed);
            rudroid_common::error!("[TCK] {e}");
        }
    }
}
fn mapped_bit(name: &str) -> usize {
    let Some(id) = name
        .strip_prefix("joystick 1 button ")
        .and_then(|i| i.parse::<usize>().ok())
    else {
        return 0;
    };
    // Unity legacy joystick order to SDL button ordinals.
    [0, 1, 2, 3, 9, 10, 4, 6, 7, 8]
        .get(id)
        .map_or(0, |i| 1 << i)
}
// Cache method/type lookups on the player thread, never scene objects or GC roots.
struct Bindings {
    base: Class,
    button: Class,
    boolean: Class,
    pointer: Class,
    id: Field,
    bt: Type,
    objects: BehaviourPruner,
    gc: GcHandles,
    visible: CheckedMethod,
    hide: CheckedMethod,
    current: CheckedMethod,
    ctor: CheckedMethod,
    down: CheckedMethod,
    up: CheckedMethod,
    read: CheckedMethod,
    axes: Option<(Class, CheckedMethod, Type)>,
    activation: Option<(CheckedMethod, CheckedMethod, CheckedMethod)>,
}
impl Bindings {
    fn discover(api: &Il2cpp, map: &Mapping) -> R<Self> {
        let base = api
            .find_class(c"TouchControlsKit", c"ControllerBase")
            .ok_or("no ControllerBase")?;
        let app = api
            .find_class(c"UnityEngine", c"Application")
            .ok_or("no application")?;
        let gc = api.verified_gc_handles(app)?;
        let objects = BehaviourPruner::discover(api.clone())?;
        let id = api.field(base, c"identifier").ok_or("no identifier")?;
        let ty = api.field_type(id).ok_or("type")?;
        if api.type_name(ty).as_deref() != Some("System.String") {
            return Err("non-string identifier");
        }

        let button = api
            .find_class(c"TouchControlsKit", c"TCKButton")
            .ok_or("button")?;
        let input = api
            .find_class(c"TouchControlsKit", c"TCKInput")
            .ok_or("input")?;
        let boolean = api.find_class(c"System", c"Boolean").ok_or("bool")?;
        let bt = api.class_type(boolean).ok_or("bool type")?;
        let visible = api
            .matching_checked_method(base, c"get_isVisible", false, &[], "System.Boolean")
            .ok_or("visible")?;
        let hide = api
            .matching_checked_method(
                base,
                c"set_isVisible",
                false,
                &["System.Boolean"],
                "System.Void",
            )
            .ok_or("hide")?;
        let pointer = api
            .find_class(c"UnityEngine.EventSystems", c"PointerEventData")
            .ok_or("pointer")?;
        let events = api
            .find_class(c"UnityEngine.EventSystems", c"EventSystem")
            .ok_or("events")?;
        let current = api
            .matching_checked_method(
                events,
                c"get_current",
                true,
                &[],
                "UnityEngine.EventSystems.EventSystem",
            )
            .ok_or("current")?;
        let ctor = api
            .matching_checked_method(
                pointer,
                c".ctor",
                false,
                &["UnityEngine.EventSystems.EventSystem"],
                "System.Void",
            )
            .ok_or("ctor")?;
        let down = api
            .matching_checked_method(
                button,
                c"OnPointerDown",
                false,
                &["UnityEngine.EventSystems.PointerEventData"],
                "System.Void",
            )
            .ok_or("down")?;
        let up = api
            .matching_checked_method(
                button,
                c"OnPointerUp",
                false,
                &["UnityEngine.EventSystems.PointerEventData"],
                "System.Void",
            )
            .ok_or("up")?;
        let read = api
            .matching_checked_method(
                input,
                c"GetButton",
                true,
                &["System.String"],
                "System.Boolean",
            )
            .ok_or("read")?;
        let axes = map.stick.as_ref().and_then(|_| {
            let class = api.find_class(c"TouchControlsKit", c"AxesBasedController")?;
            let method = api.matching_checked_method(
                class,
                c"SetAxes",
                false,
                &["System.Single", "System.Single"],
                "System.Void",
            )?;
            let float = api.class_type(api.find_class(c"System", c"Single")?)?;
            Some((class, method, float))
        });
        let activation = (|| {
            Some((
                api.matching_checked_method(input, c"get_isActive", true, &[], "System.Boolean")?,
                api.matching_checked_method(
                    input,
                    c"get_instance",
                    true,
                    &[],
                    "TouchControlsKit.TCKInput",
                )?,
                api.matching_checked_method(
                    input,
                    c"SetActive",
                    true,
                    &["System.Boolean"],
                    "System.Void",
                )?,
            ))
        })();
        Ok(Self {
            base,
            button,
            boolean,
            pointer,
            id,
            bt,
            objects,
            gc,
            visible,
            hide,
            current,
            ctor,
            down,
            up,
            read,
            axes,
            activation,
        })
    }
}
thread_local! {static METHODS:std::cell::OnceCell<R<Bindings>>=const{std::cell::OnceCell::new()};}
fn scan(
    api: &Il2cpp,
    map: &Mapping,
    first: bool,
    bits: usize,
    prev: usize,
    xy: usize,
    moved: bool,
) -> R<bool> {
    METHODS.with(|cache| {
        let bindings = cache
            .get_or_init(|| Bindings::discover(api, map))
            .as_ref()
            .map_err(|e| *e)?;
        let Bindings {
            base,
            button,
            boolean,
            pointer,
            id,
            bt,
            objects,
            gc,
            visible,
            hide,
            current,
            ctor,
            down,
            up,
            read,
            axes,
            activation,
        } = bindings;
        let (base, button, boolean, pointer, id, bt) =
            (*base, *button, *boolean, *pointer, *id, *bt);
        let mut hidden = 0;
        let mut mapped = 0;
        let count = objects.visit(
            base,
            || false,
            |obj| {
                // SAFETY: UnityFrame runs on the attached player thread. visit verifies
                // the receiver class and keeps it rooted through the callback.
                let Some(label) = (unsafe { api.read_reference_field(obj, id, gc) })? else {
                    return Ok(());
                };
                let text =
                    unsafe { api.string_utf16(label.target(), 128) }.ok_or("bad identifier")?;
                let class = unsafe { api.object_class(obj.target()) }.ok_or("class")?;

                let name = String::from_utf16_lossy(&text);
                let bit = map.bit(&name);
                // SAFETY: all calls use signatures validated on this runtime and rooted
                // receivers and arguments, synchronously on the Unity player thread.
                unsafe {
                    if first {
                        rudroid_common::diagnostic!(
                            "[TCK] {} {name}",
                            api.class_name(class).unwrap_or_default()
                        );
                    }
                    let stick = axes.as_ref().filter(|(cls, _, _)| {
                        map.stick.as_deref() == Some(name.as_ref())
                            && api.is_assignable_from(*cls, class)
                    });
                    if stick.is_none() && (bit == 0 || !api.is_assignable_from(button, class)) {
                        return Ok(());
                    }
                    // Some games deactivate the whole TCK canvas on idle or
                    // gamepad hotplug. A pointer can then be pressed locally
                    // while TCKInput.GetButton still returns false. Only call
                    // SetActive after the scene singleton is actually alive.
                    if mapped == 0 {
                        if let Some((active, instance, enable)) = activation {
                            let state =
                                api.invoke_checked(active, None, &[], gc)?.ok_or("active")?;
                            if api.copy_unboxed(&state, boolean)? == [0] {
                                let _live = api
                                    .invoke_checked(instance, None, &[], gc)?
                                    .ok_or("missing instance")?;
                                api.invoke_checked(
                                    enable,
                                    None,
                                    &[ManagedArg::Value(bt, &[1])],
                                    gc,
                                )?;
                                rudroid_common::diagnostic!("[TCK] activated touch controls");
                            }
                        }
                    }
                    if first && map.hide {
                        api.invoke_checked(hide, Some(obj), &[ManagedArg::Value(bt, &[0])], gc)?;
                        let v = api
                            .invoke_checked(visible, Some(obj), &[], gc)?
                            .ok_or("visibility")?;
                        hidden += usize::from(api.copy_unboxed(&v, boolean)? == [0]);
                    }
                    {
                        mapped += 1;
                        if let Some((_, method, float)) = stick {
                            if moved {
                                if rudroid_common::logging::diagnostics_enabled() {
                                    FOCUS_AT.store(
                                        FRAME.load(Ordering::Relaxed) + 45,
                                        Ordering::Relaxed,
                                    );
                                }
                                rudroid_common::diagnostic!(
                                    "[TCK] {name} stick=({}, {})",
                                    xy as i16,
                                    (xy >> 16) as i16
                                );
                                let x = (xy as i16 as f32 / 32768.0).to_ne_bytes();
                                let y = (-((xy >> 16) as i16 as f32) / 32768.0).to_ne_bytes();
                                api.invoke_checked(
                                    method,
                                    Some(obj),
                                    &[ManagedArg::Value(*float, &x), ManagedArg::Value(*float, &y)],
                                    gc,
                                )?;
                            }
                            return Ok(());
                        }
                        if (bits & bit != 0) != (prev & bit != 0) {
                            let press = bits & bit != 0;
                            // ButtonDown alone can update the sprite without changing touchDown.
                            let before = api
                                .invoke_checked(
                                    read,
                                    None,
                                    &[ManagedArg::Reference(Some(&label))],
                                    gc,
                                )?
                                .ok_or("before")?;
                            let es = api
                                .invoke_checked(current, None, &[], gc)?
                                .ok_or("missing EventSystem")?;
                            if rudroid_common::logging::diagnostics_enabled() {
                                let _ = focus(api, &es, gc);
                                FOCUS_AT
                                    .store(FRAME.load(Ordering::Relaxed) + 45, Ordering::Relaxed);
                            }
                            let data = api.allocate_object(pointer, gc)?;
                            api.invoke_checked(
                                ctor,
                                Some(&data),
                                &[ManagedArg::Reference(Some(&es))],
                                gc,
                            )?;
                            api.invoke_checked(
                                if press { down } else { up },
                                Some(obj),
                                &[ManagedArg::Reference(Some(&data))],
                                gc,
                            )?;
                            let v = api
                                .invoke_checked(
                                    read,
                                    None,
                                    &[ManagedArg::Reference(Some(&label))],
                                    gc,
                                )?
                                .ok_or("state")?;
                            rudroid_common::diagnostic!(
                                "[TCK] {name} press={press} GetButton={:?}->{:?}",
                                api.copy_unboxed(&before, boolean)?,
                                api.copy_unboxed(&v, boolean)?
                            );
                        }
                    }
                }
                Ok(())
            },
        )?;
        if first {
            rudroid_common::diagnostic!("[TCK] count={count} hidden={hidden} mapped={mapped}")
        }
        Ok(mapped > 0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overrides_replace_the_source_and_allow_shared_targets() {
        let mut map = Mapping {
            buttons: Default::default(),
            stick: None,
            hide: true,
        };
        map.buttons[0] = Some("Jump".into());
        map.buttons[1] = Some("Jump".into());
        assert_eq!(map.bit("joystick 1 button 0"), 0);
        assert_eq!(map.bit("Jump"), 3);
        assert_eq!(map.bit("joystick 1 button 2"), 4);
        assert_eq!(map.bit(""), 0);
    }
    #[test]
    fn legacy_buttons_are_distinct_and_unknown_controls_stay_unmapped() {
        let mut used = 0;
        for n in 0..10 {
            let bit = mapped_bit(&format!("joystick 1 button {n}"));
            assert!(bit.is_power_of_two());
            assert_eq!(used & bit, 0);
            used |= bit;
        }
        assert_eq!(mapped_bit("joystick 1 button 0"), 1);
        for id in [
            "joystick 1 analog 0",
            "joystick 1 button 10",
            "joystick 2 button 0",
            "savBtn",
            "ActiveTouch",
            "",
        ] {
            assert_eq!(mapped_bit(id), 0);
        }
    }
}

fn focus(api: &Il2cpp, es: &rudroid_unity_common::il2cpp::GcRoot, gc: &GcHandles) -> R<()> {
    let events = api
        .find_class(c"UnityEngine.EventSystems", c"EventSystem")
        .ok_or("events")?;
    let object = api.find_class(c"UnityEngine", c"Object").ok_or("object")?;
    let selected = api
        .matching_checked_method(
            events,
            c"get_currentSelectedGameObject",
            false,
            &[],
            "UnityEngine.GameObject",
        )
        .ok_or("selection")?;
    let name = api
        .matching_checked_method(object, c"get_name", false, &[], "System.String")
        .ok_or("name")?;
    // SAFETY: checked methods invoked synchronously on player thread with locally rooted results.
    unsafe {
        let target = api
            .invoke_checked(&selected, Some(es), &[], gc)?
            .ok_or("no selection")?;
        let label = api
            .invoke_checked(&name, Some(&target), &[], gc)?
            .ok_or("no name")?;
        let text = api.string_utf16(label.target(), 128).ok_or("name")?;
        rudroid_common::diagnostic!("[TCK] focus={}", String::from_utf16_lossy(&text));
    }
    Ok(())
}
