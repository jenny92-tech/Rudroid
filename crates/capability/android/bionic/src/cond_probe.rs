//! INPUT:  guest pthread_cond_* waits and the ARM64 LR captured by the assembly tail entry
//! OUTPUT: one bounded `[COND]` line per long wait naming the caller module and offset
//! POS:    opt-in timing probe for a wait that never returns; keeps no object bookkeeping
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

/// A wait shorter than this is ordinary contention, not a stall.
const THRESHOLD_MS: u128 = 120;
/// Hard cap so a pathological loop cannot fill the log.
const MAX_LINES: u32 = 240;
static LINES: AtomicU32 = AtomicU32::new(0);

/// Off unless diagnostics were requested; `RUDROID_DIAGNOSTIC_COND=0` opts out.
pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        rudroid_common::logging::diagnostics_enabled()
            && !std::env::var_os("RUDROID_DIAGNOSTIC_COND").is_some_and(|v| v == "0")
    })
}

struct Image {
    start: usize,
    end: usize,
    name: String,
}

/// First load segment of every file-backed mapping: for an ELF shared object the
/// lowest start is its link-time base, so `start` is the module offset origin.
fn images() -> &'static Vec<Image> {
    static IMAGES: OnceLock<Vec<Image>> = OnceLock::new();
    IMAGES.get_or_init(|| {
        let mut out: Vec<Image> = Vec::new();
        let Ok(maps) = std::fs::read_to_string("/proc/self/maps") else {
            return out;
        };
        for line in maps.lines() {
            let mut fields = line.split_whitespace();
            let Some(range) = fields.next() else { continue };
            let Some(perms) = fields.next() else { continue };
            let Some((lo, hi)) = range.split_once('-') else {
                continue;
            };
            let Some(path) = line.splitn(6, ' ').nth(5) else {
                continue;
            };
            let path = path.trim();
            if path.is_empty() || !path.starts_with('/') || !perms.contains('r') {
                continue;
            }
            let (Ok(lo), Ok(hi)) = (usize::from_str_radix(lo, 16), usize::from_str_radix(hi, 16))
            else {
                continue;
            };
            let name = path.rsplit('/').next().unwrap_or(path).to_owned();
            match out.iter_mut().find(|i| i.name == name) {
                Some(existing) => {
                    existing.start = existing.start.min(lo);
                    existing.end = existing.end.max(hi);
                }
                None => out.push(Image {
                    start: lo,
                    end: hi,
                    name,
                }),
            }
        }
        out
    })
}

/// `library.so+0x1a2b3c`, or the raw address when the caller is not file-backed.
fn describe(ra: usize) -> String {
    if ra == 0 {
        return "host-entry".to_owned();
    }
    for image in images() {
        if ra >= image.start && ra < image.end {
            return format!("{}+{:#x}", image.name, ra - image.start);
        }
    }
    format!("{ra:#x}")
}

/// Records the *entry* of a wait, before it blocks: a wait that never returns
/// otherwise produces no line at all.
static ENTRIES: AtomicU32 = AtomicU32::new(0);
pub(super) fn entered(kind: &str, caller: usize, cond: usize, mutex: usize, native: usize) {
    if !enabled() {
        return;
    }
    if ENTRIES.fetch_add(1, Ordering::Relaxed) >= 120 {
        return;
    }
    // SAFETY: gettid takes no arguments and touches no memory.
    let tid = unsafe { libc::syscall(libc::SYS_gettid) };
    rudroid_common::diagnostic!(
        "[COND] ENTER {kind} caller={} tid={tid} cond={cond:#x} mutex={mutex:#x} nat={native:#x}",
        describe(caller)
    );
}

/// Records one wakeup attempt so a wait can be matched to the thread that was
/// supposed to release it. Both sides print the native object address.
static SIGNALS: AtomicU32 = AtomicU32::new(0);
pub(super) fn signaled(kind: &str, cond: usize, native: usize, waiters_hint: i32) {
    if !enabled() {
        return;
    }
    if SIGNALS.fetch_add(1, Ordering::Relaxed) >= 4000 {
        return;
    }
    // SAFETY: gettid takes no arguments and touches no memory.
    let tid = unsafe { libc::syscall(libc::SYS_gettid) };
    rudroid_common::diagnostic!(
        "[COND] SIG {kind} cond={cond:#x} nat={native:#x} tid={tid} hint={waiters_hint}"
    );
}

/// Records one wait that already returned. `caller` is the LR the guest left at
/// the call site, so `describe` maps straight back to the calling function.
pub(super) fn note(kind: &str, caller: usize, started: Instant, result: i32) {
    if !enabled() {
        return;
    }
    let elapsed = started.elapsed().as_millis();
    if elapsed < THRESHOLD_MS {
        return;
    }
    if LINES.fetch_add(1, Ordering::Relaxed) >= MAX_LINES {
        return;
    }
    // SAFETY: gettid takes no arguments and touches no memory.
    let tid = unsafe { libc::syscall(libc::SYS_gettid) };
    rudroid_common::diagnostic!(
        "[COND] {kind} caller={} tid={tid} elapsed_ms={elapsed} ret={result}",
        describe(caller)
    );
}