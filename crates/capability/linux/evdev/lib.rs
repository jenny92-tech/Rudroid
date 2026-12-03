// INPUT: Linux input class and evdev device nodes.
// OUTPUT: Sorted event inventory and a verified nonblocking reader.
// POS: Shared synchronous C ABI for owner-operated Wine and Handheld Probe.
use std::ffi::{CStr, CString, OsStr};
use std::fs::{self, OpenOptions};
use std::io;
use std::os::fd::IntoRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

fn numbered(value: &[u8], prefix: &[u8]) -> bool {
    value.strip_prefix(prefix).is_some_and(|n| !n.is_empty() && n.iter().all(u8::is_ascii_digit))
}

fn inventory(root: &Path, mut visit: impl FnMut(&CStr, &CStr, &CStr)) -> io::Result<()> {
    let mut events = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if numbered(entry.file_name().as_bytes(), b"event") { events.push(entry.path()); }
    }
    events.sort();
    for event in events {
        let Ok(parent) = event.join("device").canonicalize() else { continue };
        let Some(id) = parent.file_name() else { continue };
        if !numbered(id.as_bytes(), b"input") { continue; }
        let Ok(mut name) = fs::read(parent.join("name")) else { continue };
        if name.last() == Some(&b'\n') { name.pop(); }
        let Ok(name) = CString::new(name) else { continue };
        visit(&CString::new(event.file_name().unwrap().as_bytes()).unwrap(),
              &CString::new(id.as_bytes()).unwrap(), &name);
    }
    Ok(())
}

type Visit = extern "C" fn(*const i8, *const i8, *const i8, *mut std::ffi::c_void);
// Callback strings are borrowed for this invocation.
#[no_mangle]
pub extern "C" fn rd_events(visit: Visit, user: *mut std::ffi::c_void) -> i32 {
    inventory(Path::new("/sys/class/input"), |event, id, name|
        visit(event.as_ptr().cast(), id.as_ptr().cast(), name.as_ptr().cast(), user))
        .map_or_else(|e| -e.raw_os_error().unwrap_or(5), |_| 0)
}

fn open_event(event: &[u8], id: &[u8]) -> io::Result<i32> {
    if !numbered(event, b"event") || !numbered(id, b"input") {
        return Err(io::Error::from_raw_os_error(22));
    }
    let expected = OsStr::from_bytes(id);
    if Path::new("/sys/class/input").join(OsStr::from_bytes(event)).join("device")
        .canonicalize()?.file_name() != Some(expected) {
        return Err(io::Error::from_raw_os_error(19));
    }
    let file = OpenOptions::new().read(true).custom_flags(0x800)
        .open(Path::new("/dev/input").join(OsStr::from_bytes(event)))?;
    let meta = file.metadata()?;
    let dev = meta.rdev();
    let major = ((dev >> 8) & 0xfff) | ((dev >> 32) & 0xfffff000);
    let minor = (dev & 0xff) | ((dev >> 12) & 0xffffff00);
    let target = fs::canonicalize(format!("/sys/dev/char/{major}:{minor}"))?;
    if !meta.file_type().is_char_device() || target.file_name() != Some(OsStr::from_bytes(event))
        || target.parent().and_then(Path::file_name) != Some(OsStr::from_bytes(id)) {
        return Err(io::Error::from_raw_os_error(19));
    }
    Ok(file.into_raw_fd())
}

// Safety: both pointers must reference NUL-terminated callback strings or copies.
#[no_mangle]
pub unsafe extern "C" fn rd_event_open(event: *const i8, id: *const i8) -> i32 {
    if event.is_null() || id.is_null() { return -22; }
    open_event(CStr::from_ptr(event.cast()).to_bytes(), CStr::from_ptr(id.cast()).to_bytes())
        .unwrap_or_else(|e| -e.raw_os_error().unwrap_or(5))
}
