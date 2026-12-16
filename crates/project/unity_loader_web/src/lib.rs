//! INPUT: Launcher Pack config.toml, read with Rudroid HostConfig.
//! OUTPUT: one owned C value, without borrowed pointers or shared allocators.
//! POS: Web Player policy only. X11 key codes remain in the C adapter.
use rudroid_host_config::HostConfig;
use std::sync::Mutex;

// Order matches settings.h. Keep the two shoulder aliases and back precedence
// identical to the SDL adapter, including directional remapping before keys.
const SLOTS: [&str; 12] = [
    "a", "b", "x", "y", "start", "select", "l1", "r1", "up", "down", "left", "right",
];

#[repr(C)]
#[derive(Default)]
pub struct Snapshot {
    pub status: i32,
    pub width: i32,
    pub height: i32,
    pub mode: i32,
    pub sharp: i32,
    pub fps: i32,
    pub mouse: i32,
    pub actions: [[u8; 32]; 12],
}

fn string<'a>(doc: &'a HostConfig, key: &str, default: &'a str) -> Option<&'a str> {
    match doc.node(key) {
        Some(value) => value.as_str(),
        None => Some(default),
    }
}

fn binding<'a>(doc: &'a HostConfig, slot: &str) -> Option<&'a str> {
    let (button, default) = if SLOTS[8..].contains(&slot) {
        let value = string(doc, &format!("input.dpad_remap.{slot}"), slot)?.to_ascii_lowercase();
        let dir = value.strip_prefix("dpad_").or_else(|| value.strip_prefix("dp")).unwrap_or(&value);
        if !SLOTS[8..].contains(&dir) {
            return None;
        }
        (format!("dp{dir}"), format!("DPAD_{dir}"))
    } else {
        let name = match slot {
            "select" if doc.node("input.remap.back").is_some() => "back",
            "l1" if doc.node("input.remap.l1").is_none() => "leftshoulder",
            "r1" if doc.node("input.remap.r1").is_none() => "rightshoulder",
            _ => slot,
        };
        (name.to_owned(), format!("BUTTON_{slot}"))
    };
    let name = string(doc, &format!("input.remap.{button}"), &default)?.to_ascii_uppercase();
    let code = name.strip_prefix("KEYCODE_").unwrap_or(&name);
    let fallback = match code {
        "DPAD_UP" => "up",
        "DPAD_DOWN" => "down",
        "DPAD_LEFT" => "left",
        "DPAD_RIGHT" => "right",
        "BUTTON_R1" => "mouse1",
        _ => "none",
    };
    string(doc, &format!("legacy.bindings.{code}"), fallback)
}

pub fn decode(text: &str) -> Option<Snapshot> {
    let doc = HostConfig::parse(text).ok()?;
    let dims = doc.render_dimensions().ok()?;
    let fps = match doc.node("unity.target_fps") {
        Some(value) => value.as_integer()?,
        None => 0,
    };
    if dims.width > 4096 || dims.height > 4096 || !(0..=240).contains(&fps) {
        return None;
    }
    let mouse = match doc.node("legacy.mouse_on_start") {
        Some(value) => value.as_bool()?,
        None => false,
    };
    let mut result = Snapshot {
        status: 1,
        width: dims.width,
        height: dims.height,
        sharp: dims.sharp.into(),
        fps: fps as i32,
        mouse: mouse.into(),
        mode: match string(&doc, "legacy.scale_mode", "aspect")? {
            "aspect" => 0,
            "stretch" => 1,
            "crop" => 2,
            "original" => 3,
            _ => return None,
        },
        ..Snapshot::default()
    };
    for (dest, slot) in result.actions.iter_mut().zip(SLOTS) {
        let bytes = binding(&doc, slot)?.as_bytes();
        if bytes.contains(&0) || bytes.len() >= dest.len() {
            return None;
        }
        dest[..bytes.len()].copy_from_slice(bytes);
    }
    Some(result)
}

// Each process has one settings consumer. Compare bytes, since FAT timestamps
// can miss multiple atomic rewrites within a single tick.
fn poll() -> Option<Snapshot> {
    static LAST: Mutex<String> = Mutex::new(String::new());
    let text = std::fs::read_to_string(std::env::var_os("LEGACY_TOML")?).ok()?;
    let mut last = LAST.lock().ok()?;
    if text == *last {
        return Some(Snapshot::default());
    }
    *last = text;
    decode(&last)
}

// By-value C ABI, no pointers crossing the boundary. Never unwind into Box64.
#[no_mangle]
pub extern "C" fn rudroid_web_poll() -> Snapshot {
    std::panic::catch_unwind(poll).ok().flatten().unwrap_or_else(|| Snapshot {
        status: -1,
        ..Snapshot::default()
    })
}
