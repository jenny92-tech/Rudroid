//! INPUT: a live Il2cpp module plus the host log sink
//! OUTPUT: SIGRTMIN+7 samples of the main thread (pc, lr, x0, frame-pointer
//!         chain and a raw stack scan), resolved to
//!         `Namespace.Class::Method+offset` through IL2CPP's own MethodInfo
//!         table, or to `module+offset` for native frames
//! POS:    answers "which method is the main thread blocked in" for the
//!         station-keeping hang; read-only, never mutates guest state

use rudroid_common::host_api::HostApiV0;
use rudroid_common::registry::HostStr;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::sync::atomic::{AtomicUsize, Ordering};

const SIG: c_int = 48; // SIGRTMIN + 7 on glibc/aarch64
const NSAMP: usize = 512;
const SAMPLE_GAP_MS: u64 = 3;
const MAXFRAME: usize = 24;
const STACK_WORDS: usize = 768;
const MODULES: usize = 512;

type FnDomainGet = unsafe extern "C-unwind" fn() -> *mut c_void;
type FnThreadAttach = unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void;
type FnGetAssemblies = unsafe extern "C-unwind" fn(*mut c_void, *mut usize) -> *mut *mut c_void;
type FnAssemblyImage = unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void;
type FnImgClassCount = unsafe extern "C-unwind" fn(*mut c_void) -> usize;
type FnImgClass = unsafe extern "C-unwind" fn(*mut c_void, usize) -> *mut c_void;
type FnClassMethods = unsafe extern "C-unwind" fn(*mut c_void, *mut *mut c_void) -> *mut c_void;
type FnStr = unsafe extern "C-unwind" fn(*mut c_void) -> *const c_char;

#[derive(Clone, Copy)]
struct Api {
    domain_get: FnDomainGet,
    thread_attach: Option<FnThreadAttach>,
    get_assemblies: FnGetAssemblies,
    assembly_image: FnAssemblyImage,
    img_class_count: FnImgClassCount,
    img_class: FnImgClass,
    class_methods: FnClassMethods,
    method_name: FnStr,
    class_name: FnStr,
    class_ns: FnStr,
}

struct Table {
    /// (entry pointer, MethodInfo*) sorted by entry.
    entries: Vec<(usize, usize)>,
}

static TEXT_LO: [AtomicUsize; 8] = [const { AtomicUsize::new(0) }; 8];
static TEXT_HI: [AtomicUsize; 8] = [const { AtomicUsize::new(0) }; 8];
static STACK_LO: AtomicUsize = AtomicUsize::new(0);
static STACK_HI: AtomicUsize = AtomicUsize::new(0);
static MODULE_LO: [AtomicUsize; MODULES] = [const { AtomicUsize::new(0) }; MODULES];
static MODULE_HI: [AtomicUsize; MODULES] = [const { AtomicUsize::new(0) }; MODULES];
static MODULE_TAG: [AtomicUsize; MODULES] = [const { AtomicUsize::new(0) }; MODULES];
static MODULE_COUNT: AtomicUsize = AtomicUsize::new(0);
static MODULE_NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

static SAMPLE_PC: [AtomicUsize; NSAMP] = [const { AtomicUsize::new(0) }; NSAMP];
static SAMPLE_LR: [AtomicUsize; NSAMP] = [const { AtomicUsize::new(0) }; NSAMP];
static SAMPLE_X0: [AtomicUsize; NSAMP] = [const { AtomicUsize::new(0) }; NSAMP];
static SAMPLE_FPCOUNT: [AtomicUsize; NSAMP] = [const { AtomicUsize::new(0) }; NSAMP];
static SAMPLE_FP: [[AtomicUsize; MAXFRAME]; NSAMP] =
    [const { [const { AtomicUsize::new(0) }; MAXFRAME] }; NSAMP];
static SCAN_COUNT: [AtomicUsize; NSAMP] = [const { AtomicUsize::new(0) }; NSAMP];
static SCAN: [[AtomicUsize; MAXFRAME]; NSAMP] =
    [const { [const { AtomicUsize::new(0) }; MAXFRAME] }; NSAMP];
static API_G: std::sync::OnceLock<Api> = std::sync::OnceLock::new();
static TABLE_G: std::sync::OnceLock<Table> = std::sync::OnceLock::new();
static HOST_G: std::sync::OnceLock<HostApiV0> = std::sync::OnceLock::new();
static SAMPLE_IDX: AtomicUsize = AtomicUsize::new(0);
static IN_HANDLER: AtomicUsize = AtomicUsize::new(0);

fn log(host: &HostApiV0, message: &str) {
    host.log_line(c"VS_PROBE", message);
}

fn in_text(addr: usize) -> bool {
    for index in 0..TEXT_LO.len() {
        let lo = TEXT_LO[index].load(Ordering::Acquire);
        let hi = TEXT_HI[index].load(Ordering::Acquire);
        if lo != 0 && addr >= lo && addr < hi {
            return true;
        }
    }
    false
}

extern "C" fn handler(_sig: c_int, _info: *mut c_void, context: *mut c_void) {
    if context.is_null() || IN_HANDLER.swap(1, Ordering::AcqRel) != 0 {
        return;
    }
    // SAFETY: the kernel passes a `ucontext_t` for SA_SIGINFO handlers.
    let context = unsafe { &*(context as *const libc::ucontext_t) };
    let machine = &context.uc_mcontext;
    let pc = machine.pc as usize;
    let sp = machine.sp as usize;
    let lr = machine.regs[30] as usize;
    let fp = machine.regs[29] as usize;
    let x0 = machine.regs[0] as usize;
    let lo = STACK_LO.load(Ordering::Acquire);
    let hi = STACK_HI.load(Ordering::Acquire);
    let slot = SAMPLE_IDX.fetch_add(1, Ordering::AcqRel);
    if slot < NSAMP {
        SAMPLE_PC[slot].store(pc, Ordering::Release);
        if slot == 0 {
            SAMPLE_LR[slot].store(lr, Ordering::Release);
            SAMPLE_X0[slot].store(x0, Ordering::Release);
            let in_stack = |addr: usize| hi > lo && addr >= lo && addr + 16 <= hi && addr % 8 == 0;
            if in_stack(fp) {
                let mut frame = fp;
                let mut frames = 0usize;
                while frames < MAXFRAME && in_stack(frame) {
                    // SAFETY: `frame` is a validated frame-pointer slot inside the
                    // interrupted thread's own stack mapping.
                    let next = unsafe { (frame as *const usize).read() };
                    let saved_lr = unsafe { (frame as *const usize).add(1).read() };
                    SAMPLE_FP[slot][frames].store(saved_lr, Ordering::Release);
                    frames += 1;
                    if next <= frame || !in_stack(next) {
                        break;
                    }
                    frame = next;
                }
                SAMPLE_FPCOUNT[slot].store(frames, Ordering::Release);
            }
            if hi > lo && sp >= lo && sp + 8 <= hi {
                let room = (hi - sp) / 8;
                let wanted = room.min(STACK_WORDS);
                // SAFETY: the read is clamped to the thread's own stack mapping.
                let words = unsafe { std::slice::from_raw_parts(sp as *const usize, wanted) };
                let mut found = 0usize;
                for &word in words {
                    if found >= MAXFRAME {
                        break;
                    }
                    if word > 0x1000 && in_text(word) {
                        SCAN[slot][found].store(word, Ordering::Release);
                        found += 1;
                    }
                }
                SCAN_COUNT[slot].store(found, Ordering::Release);
            }
        }
    }
    IN_HANDLER.store(0, Ordering::Release);
}

/// Publish the main stack mapping and every file-backed mapping for naming.
fn publish_modules() {
    let Ok(maps) = std::fs::read_to_string("/proc/self/maps") else {
        return;
    };
    let mut names: Vec<String> = Vec::new();
    let mut count = 0usize;
    for line in maps.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 2 {
            continue;
        }
        let Some((lo, hi)) = fields[0].split_once('-') else { continue };
        let (Ok(lo), Ok(hi)) = (usize::from_str_radix(lo, 16), usize::from_str_radix(hi, 16)) else {
            continue;
        };
        // fields: [range, perms, offset, dev, inode, path]
        let path = if fields.len() > 5 { fields[5] } else { "" };
        if path == "[stack]" {
            STACK_LO.store(lo, Ordering::Release);
            STACK_HI.store(hi, Ordering::Release);
            continue;
        }
        if !path.starts_with('/') || count >= MODULES {
            continue;
        }
        let base = path.rsplit('/').next().unwrap_or(path).to_string();
        let tag = match names.iter().position(|existing| *existing == base) {
            Some(index) => index,
            None => {
                names.push(base);
                names.len() - 1
            }
        };
        MODULE_TAG[count].store(tag, Ordering::Release);
        MODULE_LO[count].store(lo, Ordering::Release);
        MODULE_HI[count].store(hi, Ordering::Release);
        count += 1;
    }
    MODULE_COUNT.store(count, Ordering::Release);
    let _ = MODULE_NAMES.set(names);
}

fn module_of(addr: usize) -> Option<(String, usize)> {
    let names = MODULE_NAMES.get()?;
    for index in 0..MODULE_COUNT.load(Ordering::Acquire) {
        let lo = MODULE_LO[index].load(Ordering::Acquire);
        let hi = MODULE_HI[index].load(Ordering::Acquire);
        if addr >= lo && addr < hi {
            let tag = MODULE_TAG[index].load(Ordering::Acquire);
            let path = names.get(tag).cloned().unwrap_or_default();
            let base = path.rsplit('/').next().unwrap_or(&path).to_string();
            return Some((base, addr - lo));
        }
    }
    None
}

fn key_of(table: &Table, pc: usize) -> usize {
    let index = match table.entries.binary_search_by_key(&pc, |&(entry, _)| entry) {
        Ok(index) => index,
        Err(0) => return pc & !0xFFF,
        Err(index) => index - 1,
    };
    let (entry, _) = table.entries[index];
    if pc.wrapping_sub(entry) <= 0x2_0000 {
        entry
    } else {
        pc & !0xFFF
    }
}

fn publish_text_ranges() {
    let mut slot = 0usize;
    if let Ok(maps) = std::fs::read_to_string("/proc/self/maps") {
        for line in maps.lines() {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.len() < 2 || !fields[1].contains('x') || !line.contains("libil2cpp") {
                continue;
            }
            let Some((lo, hi)) = fields[0].split_once('-') else { continue };
            let (Ok(lo), Ok(hi)) = (usize::from_str_radix(lo, 16), usize::from_str_radix(hi, 16)) else {
                continue;
            };
            if slot >= TEXT_LO.len() {
                break;
            }
            TEXT_LO[slot].store(lo, Ordering::Release);
            TEXT_HI[slot].store(hi, Ordering::Release);
            slot += 1;
        }
    }
    for index in slot..TEXT_LO.len() {
        TEXT_LO[index].store(0, Ordering::Release);
        TEXT_HI[index].store(0, Ordering::Release);
    }
}

fn build_table(api: &Api, host: &HostApiV0) -> Option<Table> {
    // SAFETY: IL2CPP metadata accessors on a live, initialised domain.
    unsafe {
        let domain = (api.domain_get)();
        if domain.is_null() {
            log(host, "sampler: no il2cpp domain");
            return None;
        }
        if let Some(attach) = api.thread_attach {
            (attach)(domain);
        }
        let mut count = 0usize;
        let assemblies = (api.get_assemblies)(domain, &mut count);
        if assemblies.is_null() || count == 0 || count > 65_536 {
            log(host, "sampler: no assemblies");
            return None;
        }
        let mut entries: Vec<(usize, usize)> = Vec::with_capacity(400_000);
        for &assembly in std::slice::from_raw_parts(assemblies, count) {
            let image = (api.assembly_image)(assembly);
            if image.is_null() {
                continue;
            }
            for index in 0..(api.img_class_count)(image) {
                let class = (api.img_class)(image, index);
                if class.is_null() {
                    continue;
                }
                let mut iterator: *mut c_void = std::ptr::null_mut();
                loop {
                    let method = (api.class_methods)(class, &mut iterator);
                    if method.is_null() {
                        break;
                    }
                    let entry = (method as *const usize).read();
                    if entry > 0x1000 {
                        entries.push((entry, method as usize));
                    }
                }
            }
        }
        entries.sort_unstable_by_key(|&(entry, _)| entry);
        entries.dedup_by_key(|&mut (entry, _)| entry);
        log(host, &format!("sampler: methods={}", entries.len()));
        Some(Table { entries })
    }
}

unsafe fn cstr(text: *const c_char) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: IL2CPP owns these NUL-terminated strings.
    Some(unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned())
}

fn describe(api: &Api, table: &Table, addr: usize) -> String {
    let module = module_of(addr)
        .map(|(name, offset)| format!("{name}+0x{offset:x}"))
        .unwrap_or_else(|| format!("@{addr:x}"));
    let index = match table.entries.binary_search_by_key(&addr, |&(entry, _)| entry) {
        Ok(index) => index,
        Err(0) => return module,
        Err(index) => index - 1,
    };
    let (entry, method) = table.entries[index];
    let offset = addr.wrapping_sub(entry);
    if offset > 0x2_0000 {
        return module;
    }
    // SAFETY: MethodInfo pointers came from the live metadata table; the klass
    // slot is validated before any string is read through it. Scavenged stack
    // words can land inside il2cpp text by accident, so the MethodInfo itself
    // must live in the engine's own metadata mapping.
    if !module_of(method).is_some_and(|(name, _)| name.starts_with("libil2cpp")) {
        return module;
    }
    unsafe {
        let klass = (method as *const usize).add(3).read();
        let mut class = String::new();
        let mut namespace = String::new();
        if klass > 0x1_0000 && klass % 8 == 0 {
            if let Some(text) = cstr((api.class_name)(klass as *mut c_void)) {
                class = text;
            }
            if let Some(text) = cstr((api.class_ns)(klass as *mut c_void)) {
                namespace = text;
            }
        }
        let name = cstr((api.method_name)(method as *mut c_void)).unwrap_or_else(|| "?".into());
        if class.is_empty() {
            format!("{name}+0x{offset:x} [{module}]")
        } else if namespace.is_empty() {
            format!("{class}::{name}+0x{offset:x}")
        } else {
            format!("{namespace}.{class}::{name}+0x{offset:x}")
        }
    }
}

/// Public resolution helpers for the main-thread probes in `probe.rs`.
pub(crate) fn describe_any(addr: usize) -> String {
    match (API_G.get(), TABLE_G.get()) {
        (Some(api), Some(table)) => describe(api, table, addr),
        _ => format!("@{addr:x}"),
    }
}

fn il2cpp_text(addr: usize) -> bool {
    in_text(addr)
}

/// Dump the managed return addresses currently on the caller's stack. Must be
/// called from the thread whose stack is of interest (the managed main thread).
pub(crate) fn dump_managed_stack(limit: usize) {
    let Some(host) = HOST_G.get() else { return };
    let sp: usize;
    // SAFETY: reads the stack pointer of the current frame only.
    unsafe {
        std::arch::asm!("mov {0}, sp", out(reg) sp, options(nomem, nostack));
    }
    let hi = STACK_HI.load(Ordering::Acquire);
    if hi <= sp {
        log(host, "mstk: no stack bounds");
        return;
    }
    let count = ((hi - sp) / 8).min(4096);
    // SAFETY: the read stays inside the caller's own stack mapping.
    let words = unsafe { std::slice::from_raw_parts(sp as *const usize, count) };
    let mut shown = 0usize;
    for &word in words {
        if shown >= limit {
            break;
        }
        if word > 0x1000 && il2cpp_text(word) {
            log(host, &format!("  mstk[{shown}] {}", describe_any(word)));
            shown += 1;
        }
    }
}

fn resolve(host: &HostApiV0, module: usize, name: &CStr) -> usize {
    (host.so_symbol)(module as *mut c_void, HostStr::new(name))
}

/// # Safety
/// `module` must be the live Il2cpp load base; called once during install.
pub(crate) unsafe fn spawn(host: &HostApiV0, module: usize) {
    let host = *host;
    std::thread::spawn(move || {
        // Resolve the API surface through the host's own symbol table, which is
        // what the kit already uses for every other Il2cpp call.
        let symbol = |name: &CStr| resolve(&host, module, name);
        let api = Api {
            domain_get: unsafe { std::mem::transmute::<usize, FnDomainGet>(symbol(c"il2cpp_domain_get")) },
            thread_attach: match symbol(c"il2cpp_thread_attach") {
                0 => None,
                address => Some(unsafe { std::mem::transmute::<usize, FnThreadAttach>(address) }),
            },
            get_assemblies: unsafe {
                std::mem::transmute::<usize, FnGetAssemblies>(symbol(c"il2cpp_domain_get_assemblies"))
            },
            assembly_image: unsafe {
                std::mem::transmute::<usize, FnAssemblyImage>(symbol(c"il2cpp_assembly_get_image"))
            },
            img_class_count: unsafe {
                std::mem::transmute::<usize, FnImgClassCount>(symbol(c"il2cpp_image_get_class_count"))
            },
            img_class: unsafe {
                std::mem::transmute::<usize, FnImgClass>(symbol(c"il2cpp_image_get_class"))
            },
            class_methods: unsafe {
                std::mem::transmute::<usize, FnClassMethods>(symbol(c"il2cpp_class_get_methods"))
            },
            method_name: unsafe { std::mem::transmute::<usize, FnStr>(symbol(c"il2cpp_method_get_name")) },
            class_name: unsafe { std::mem::transmute::<usize, FnStr>(symbol(c"il2cpp_class_get_name")) },
            class_ns: unsafe { std::mem::transmute::<usize, FnStr>(symbol(c"il2cpp_class_get_namespace")) },
        };
        if (api.domain_get as usize) == 0 || (api.get_assemblies as usize) == 0 {
            log(&host, "sampler: il2cpp API unavailable");
            return;
        }
        // Let managed startup and the boot chain settle before sampling.
        std::thread::sleep(std::time::Duration::from_secs(25));
        let Some(table_owned) = build_table(&api, &host) else {
            return;
        };
        let _ = API_G.set(api);
        let _ = HOST_G.set(host);
        let _ = TABLE_G.set(table_owned);
        let Some(table) = TABLE_G.get() else { return };
        publish_text_ranges();
        publish_modules();
        log(
            &host,
            &format!(
                "maps: modules={} stack={:x}-{:x}",
                MODULE_COUNT.load(Ordering::Acquire),
                STACK_LO.load(Ordering::Acquire),
                STACK_HI.load(Ordering::Acquire)
            ),
        );
        if let Ok(maps) = std::fs::read_to_string("/proc/self/maps") {
            let mut shown = 0usize;
            for line in maps.lines() {
                let fields: Vec<&str> = line.split_whitespace().collect();
                if fields.len() < 6 || !fields[5].starts_with('/') || shown >= 40 {
                    continue;
                }
                let base = fields[5].rsplit('/').next().unwrap_or(fields[5]);
                log(&host, &format!("map {} {} {}", fields[0], fields[1], base));
                shown += 1;
            }
        }
        // SAFETY: alt-stack + handler installed before any signal is sent.
        unsafe {
            let mut alt: libc::stack_t = std::mem::zeroed();
            let mut buffer = [0u8; 64 * 1024];
            alt.ss_sp = buffer.as_mut_ptr().cast();
            alt.ss_size = buffer.len();
            alt.ss_flags = 0;
            libc::sigaltstack(&alt, std::ptr::null_mut());
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = handler as usize;
            action.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK | libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(SIG, &action, std::ptr::null_mut());
        }
        log(&host, "sampler: armed");
        let pid = std::process::id() as i32;
        for _ in 0..NSAMP {
            // SAFETY: thread-directed signal to the main thread only.
            unsafe {
                libc::syscall(libc::SYS_tgkill, pid, pid, SIG);
            }
            std::thread::sleep(std::time::Duration::from_millis(SAMPLE_GAP_MS));
        }
        let taken = SAMPLE_IDX.load(Ordering::Acquire).min(NSAMP);
        log(&host, &format!("sampler: collected {taken} samples"));
        let pc0 = SAMPLE_PC[0].load(Ordering::Acquire);
        if pc0 != 0 {
            log(
                &host,
                &format!(
                    "sample 0 pc={pc0:x} x0={:x} {}",
                    SAMPLE_X0[0].load(Ordering::Acquire),
                    describe(&api, &table, pc0)
                ),
            );
            for frame in 0..SAMPLE_FPCOUNT[0].load(Ordering::Acquire) {
                let addr = SAMPLE_FP[0][frame].load(Ordering::Acquire);
                if addr != 0 {
                    log(&host, &format!("  fp[{frame}] {}", describe(&api, &table, addr)));
                }
            }
            let scanned = SCAN_COUNT[0].load(Ordering::Acquire);
            for frame in 0..scanned.min(16) {
                let addr = SCAN[0][frame].load(Ordering::Acquire);
                log(&host, &format!("  stk[{frame}] {}", describe(&api, &table, addr)));
            }
        }
        let mut groups: Vec<(usize, usize, usize)> = Vec::new();
        let mut managed = 0usize;
        for slot in 0..taken {
            let pc = SAMPLE_PC[slot].load(Ordering::Acquire);
            if pc == 0 {
                continue;
            }
            if in_text(pc) {
                managed += 1;
            }
            let key = key_of(&table, pc);
            match groups.iter_mut().find(|group| group.0 == key) {
                Some(group) => group.1 += 1,
                None => groups.push((key, 1, pc)),
            }
        }
        groups.sort_unstable_by(|left, right| right.1.cmp(&left.1));
        log(&host, &format!("sampler: managed_pc={managed}/{taken}"));
        for (rank, &(_, count, pc)) in groups.iter().take(24).enumerate() {
            log(&host, &format!("  hot[{rank}] x{count} {}", describe(&api, &table, pc)));
        }
        log(&host, "sampler: done");
    });
}
