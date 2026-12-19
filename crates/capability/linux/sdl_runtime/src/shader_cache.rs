//! INPUT:  HostConfig `[gpu]` cache switches, native GLES driver identity and post-rewrite shader sources
//! OUTPUT:  driver-fingerprinted persistent program-binary store, cross-platform GLSL corpus and precompile stamps
//! POS:    safe shader-cache state and disk I/O; native GL calls stay in `shader_gl` and `shader_precompile`
#![forbid(unsafe_code)]

use rudroid_common::{host_api::HostApiV0, sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

const BINARY_MAGIC: &[u8; 4] = b"RSHB";
const BINARY_VERSION: u32 = 1;
const BINARY_HEADER_LEN: usize = 4 + 4 + 4 + 4 + 32;
pub(super) const MAX_BINARY_BYTES: usize = 4 * 1024 * 1024;

const CORPUS_MAGIC: &[u8; 4] = b"RSHC";
const CORPUS_VERSION: u32 = 1;
const MAX_CORPUS_ENTRIES: usize = 4096;
const MAX_CORPUS_STAGES: usize = 8;
const MAX_CORPUS_BINDINGS: usize = 128;
const MAX_SOURCE_BYTES: usize = 1024 * 1024;
const MAX_NAME_BYTES: usize = 256;

const DEFAULT_MAX_ENTRIES: usize = 2048;
const DEFAULT_MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_CONSECUTIVE_REJECTS: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Config {
    pub enabled: bool,
    pub stats: bool,
    pub record_corpus: bool,
    pub root_dir: Option<PathBuf>,
    pub corpus_path: Option<PathBuf>,
    pub max_entries: usize,
    pub max_bytes: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: false,
            stats: false,
            record_corpus: false,
            root_dir: None,
            corpus_path: None,
            max_entries: DEFAULT_MAX_ENTRIES,
            max_bytes: DEFAULT_MAX_BYTES,
        }
    }
}

impl Config {
    pub fn active(&self) -> bool {
        self.enabled || self.stats || self.record_corpus
    }

    pub fn from_host_api(api: &HostApiV0) -> Self {
        let enabled = api.config_bool(c"gpu.shaderCache", false);
        let stats = api.config_bool(c"gpu.shaderCacheStats", false)
            || rudroid_common::logging::diagnostics_enabled();
        let record_corpus = api.config_bool(c"gpu.shaderCorpusRecord", false);
        let explicit_dir = api
            .config_string(c"gpu.shaderCacheDir", 4096)
            .filter(|s| !s.is_empty());
        let android_cache = api
            .config_string(c"paths.android_cache", 4096)
            .filter(|s| !s.is_empty());
        let root_dir = explicit_dir
            .map(PathBuf::from)
            .or_else(|| android_cache.map(|dir| PathBuf::from(dir).join("rudroid-shader-cache")));
        let corpus_path = api
            .config_string(c"gpu.shaderCorpusPath", 4096)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| root_dir.as_ref().map(|dir| dir.join("corpus.rshc")));
        let max_entries = api
            .config_i64(c"gpu.shaderCacheMaxEntries", DEFAULT_MAX_ENTRIES as i64)
            .clamp(64, 16384) as usize;
        let max_bytes = api
            .config_i64(c"gpu.shaderCacheMaxBytes", DEFAULT_MAX_BYTES as i64)
            .clamp(1024 * 1024, 256 * 1024 * 1024) as u64;
        Self {
            enabled,
            stats,
            record_corpus,
            root_dir,
            corpus_path,
            max_entries,
            max_bytes,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DriverFingerprint {
    pub vendor: String,
    pub renderer: String,
    pub version: String,
    pub glsl_version: String,
    pub binary_formats: Vec<u32>,
    pub policy_gles2: bool,
    pub policy_refraction: bool,
    pub policy_skip: bool,
}

impl DriverFingerprint {
    pub fn new(
        vendor: String,
        renderer: String,
        version: String,
        glsl_version: String,
        mut binary_formats: Vec<u32>,
        policy: super::shader_policy::Policy,
    ) -> Self {
        binary_formats.sort_unstable();
        binary_formats.dedup();
        Self {
            vendor,
            renderer,
            version,
            glsl_version,
            binary_formats,
            policy_gles2: policy.gles2,
            policy_refraction: policy.refraction,
            policy_skip: policy.skip,
        }
    }

    pub fn supports_program_binary(&self) -> bool {
        !self.binary_formats.is_empty()
    }

    pub fn supports_format(&self, format: u32) -> bool {
        self.binary_formats.binary_search(&format).is_ok()
    }

    pub fn id(&self) -> String {
        let mut h = sha256::Sha256::new();
        h.update(b"RSHD-v1\0");
        update_len_str(&mut h, &self.vendor);
        update_len_str(&mut h, &self.renderer);
        update_len_str(&mut h, &self.version);
        update_len_str(&mut h, &self.glsl_version);
        h.update(&(self.binary_formats.len() as u32).to_le_bytes());
        for fmt in &self.binary_formats {
            h.update(&fmt.to_le_bytes());
        }
        let policy_bits = (u8::from(self.policy_gles2))
            | (u8::from(self.policy_refraction) << 1)
            | (u8::from(self.policy_skip) << 2);
        h.update(&[policy_bits]);
        sha256::hex(&h.finish()[..8])
    }

    pub fn describe(&self) -> String {
        let formats: Vec<String> = self
            .binary_formats
            .iter()
            .map(|f| format!("0x{f:04x}"))
            .collect();
        format!(
            "version=1\nid={}\nvendor={}\nrenderer={}\ngl_version={}\nglsl_version={}\nbinary_formats={}\npolicy_gles2={}\npolicy_refraction={}\npolicy_skip={}\n",
            self.id(),
            self.vendor,
            self.renderer,
            self.version,
            self.glsl_version,
            formats.join(","),
            self.policy_gles2,
            self.policy_refraction,
            self.policy_skip,
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ShaderStage {
    pub kind: u32,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct AttribBinding {
    pub name: String,
    pub index: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ProgramSource {
    pub stages: Vec<ShaderStage>,
    pub bindings: Vec<AttribBinding>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct ProgramKey([u8; 32]);

impl ProgramKey {
    pub fn hex(&self) -> String {
        sha256::hex(&self.0)
    }
}

impl ProgramSource {
    pub fn canonical(mut stages: Vec<ShaderStage>, mut bindings: Vec<AttribBinding>) -> Option<Self> {
        if stages.is_empty() || stages.len() > MAX_CORPUS_STAGES || bindings.len() > MAX_CORPUS_BINDINGS {
            return None;
        }
        if stages.iter().any(|s| s.source.is_empty() || s.source.len() > MAX_SOURCE_BYTES) {
            return None;
        }
        if bindings.iter().any(|b| b.name.is_empty() || b.name.len() > MAX_NAME_BYTES) {
            return None;
        }
        stages.sort();
        bindings.sort();
        bindings.dedup();
        Some(Self { stages, bindings })
    }

    pub fn key(&self) -> ProgramKey {
        let mut h = sha256::Sha256::new();
        h.update(b"RSHP-v1\0");
        h.update(&(self.stages.len() as u32).to_le_bytes());
        for stage in &self.stages {
            h.update(&stage.kind.to_le_bytes());
            update_len_str(&mut h, &stage.source);
        }
        h.update(&(self.bindings.len() as u32).to_le_bytes());
        for binding in &self.bindings {
            h.update(&binding.index.to_le_bytes());
            update_len_str(&mut h, &binding.name);
        }
        ProgramKey(h.finish())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CachedBinary {
    pub format: u32,
    pub bytes: Vec<u8>,
}

pub(super) fn encode_binary(format: u32, bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.is_empty() || bytes.len() > MAX_BINARY_BYTES {
        return None;
    }
    let checksum = sha256::digest(bytes);
    let mut out = Vec::with_capacity(BINARY_HEADER_LEN + bytes.len());
    out.extend_from_slice(BINARY_MAGIC);
    out.extend_from_slice(&BINARY_VERSION.to_le_bytes());
    out.extend_from_slice(&format.to_le_bytes());
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&checksum);
    out.extend_from_slice(bytes);
    Some(out)
}

pub(super) fn decode_binary(raw: &[u8]) -> Option<CachedBinary> {
    if raw.len() <= BINARY_HEADER_LEN {
        return None;
    }
    if &raw[0..4] != BINARY_MAGIC {
        return None;
    }
    let version = u32::from_le_bytes(raw[4..8].try_into().ok()?);
    if version != BINARY_VERSION {
        return None;
    }
    let format = u32::from_le_bytes(raw[8..12].try_into().ok()?);
    let payload_len = u32::from_le_bytes(raw[12..16].try_into().ok()?) as usize;
    if payload_len == 0 || payload_len > MAX_BINARY_BYTES {
        return None;
    }
    if raw.len() != BINARY_HEADER_LEN + payload_len {
        return None;
    }
    let payload = &raw[BINARY_HEADER_LEN..];
    if sha256::digest(payload) != raw[16..48] {
        return None;
    }
    Some(CachedBinary {
        format,
        bytes: payload.to_vec(),
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Corpus {
    entries: Vec<ProgramSource>,
    seen: HashSet<ProgramKey>,
}

impl Corpus {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn entries(&self) -> &[ProgramSource] {
        &self.entries
    }

    pub fn insert(&mut self, program: ProgramSource) -> bool {
        if self.entries.len() >= MAX_CORPUS_ENTRIES {
            return false;
        }
        let key = program.key();
        if self.seen.insert(key) {
            self.entries.push(program);
            true
        } else {
            false
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(CORPUS_MAGIC);
        out.extend_from_slice(&CORPUS_VERSION.to_le_bytes());
        out.extend_from_slice(&(self.entries.len() as u32).to_le_bytes());
        for entry in &self.entries {
            out.extend_from_slice(&(entry.stages.len() as u32).to_le_bytes());
            for stage in &entry.stages {
                out.extend_from_slice(&stage.kind.to_le_bytes());
                out.extend_from_slice(&(stage.source.len() as u32).to_le_bytes());
                out.extend_from_slice(stage.source.as_bytes());
            }
            out.extend_from_slice(&(entry.bindings.len() as u32).to_le_bytes());
            for binding in &entry.bindings {
                out.extend_from_slice(&binding.index.to_le_bytes());
                out.extend_from_slice(&(binding.name.len() as u32).to_le_bytes());
                out.extend_from_slice(binding.name.as_bytes());
            }
        }
        out
    }

    pub fn decode(raw: &[u8]) -> Result<Self, String> {
        if raw.len() < 12 || &raw[0..4] != CORPUS_MAGIC {
            return Err("invalid shader corpus header".into());
        }
        let version = read_u32(raw, &mut 4)?;
        if version != CORPUS_VERSION {
            return Err(format!("unsupported shader corpus version {version}"));
        }
        let mut cursor = 8;
        let count = read_u32(raw, &mut cursor)? as usize;
        if count > MAX_CORPUS_ENTRIES {
            return Err(format!("shader corpus entry count {count} exceeds limit"));
        }
        let mut corpus = Self::default();
        for _ in 0..count {
            let stage_count = read_u32(raw, &mut cursor)? as usize;
            if stage_count == 0 || stage_count > MAX_CORPUS_STAGES {
                return Err("invalid stage count in shader corpus".into());
            }
            let mut stages = Vec::with_capacity(stage_count);
            for _ in 0..stage_count {
                let kind = read_u32(raw, &mut cursor)?;
                let len = read_u32(raw, &mut cursor)? as usize;
                if len == 0 || len > MAX_SOURCE_BYTES {
                    return Err("invalid shader source length in corpus".into());
                }
                let source = read_utf8(raw, &mut cursor, len)?;
                stages.push(ShaderStage { kind, source });
            }
            let binding_count = read_u32(raw, &mut cursor)? as usize;
            if binding_count > MAX_CORPUS_BINDINGS {
                return Err("invalid binding count in shader corpus".into());
            }
            let mut bindings = Vec::with_capacity(binding_count);
            for _ in 0..binding_count {
                let index = read_u32(raw, &mut cursor)?;
                let len = read_u32(raw, &mut cursor)? as usize;
                if len == 0 || len > MAX_NAME_BYTES {
                    return Err("invalid attribute name length in corpus".into());
                }
                let name = read_utf8(raw, &mut cursor, len)?;
                bindings.push(AttribBinding { name, index });
            }
            let program = ProgramSource::canonical(stages, bindings)
                .ok_or_else(|| "invalid shader program entry in corpus".to_owned())?;
            corpus.insert(program);
        }
        if cursor != raw.len() {
            return Err("trailing bytes in shader corpus".into());
        }
        Ok(corpus)
    }

    pub fn load_file(path: &Path) -> Result<Self, String> {
        let raw = fs::read(path).map_err(|e| format!("read shader corpus {}: {e}", path.display()))?;
        Self::decode(&raw)
    }

    pub fn save_file(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)
                .map_err(|e| format!("create corpus dir {}: {e}", parent.display()))?;
        }
        atomic_write(path, &self.encode())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PrecompileStamp {
    pub fingerprint: String,
    pub corpus_sha256: String,
    pub total: usize,
    pub compiled: usize,
    pub cached: usize,
    pub failed: usize,
}

impl PrecompileStamp {
    pub fn format(&self) -> String {
        format!(
            "version=1\nfingerprint={}\ncorpus_sha256={}\ntotal={}\ncompiled={}\ncached={}\nfailed={}\n",
            self.fingerprint,
            self.corpus_sha256,
            self.total,
            self.compiled,
            self.cached,
            self.failed
        )
    }

    pub fn parse(text: &str) -> Option<Self> {
        let mut fields = BTreeMap::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let (k, v) = line.split_once('=')?;
            fields.insert(k.trim(), v.trim());
        }
        if fields.get("version").copied() != Some("1") {
            return None;
        }
        let fingerprint = (*fields.get("fingerprint")?).to_owned();
        let corpus_sha256 = (*fields.get("corpus_sha256")?).to_owned();
        let total = fields.get("total")?.parse().ok()?;
        let compiled = fields.get("compiled")?.parse().ok()?;
        let cached = fields.get("cached")?.parse().ok()?;
        let failed = fields.get("failed")?.parse().ok()?;
        if compiled + cached + failed != total {
            return None;
        }
        Some(Self {
            fingerprint,
            corpus_sha256,
            total,
            compiled,
            cached,
            failed,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum StampStatus {
    UpToDate,
    NeedsPrecompile(&'static str),
}

pub(super) struct DiskStore {
    dir: PathBuf,
    fingerprint: DriverFingerprint,
    max_entries: usize,
    max_bytes: u64,
    entry_count: usize,
    total_bytes: u64,
}

impl DiskStore {
    pub fn open(
        root_dir: &Path,
        fingerprint: DriverFingerprint,
        max_entries: usize,
        max_bytes: u64,
    ) -> Result<Self, String> {
        let dir = root_dir.join(fingerprint.id());
        fs::create_dir_all(&dir)
            .map_err(|e| format!("create shader cache dir {}: {e}", dir.display()))?;
        let fp_path = dir.join("fingerprint.txt");
        if !fp_path.exists() {
            let _ = atomic_write(&fp_path, fingerprint.describe().as_bytes());
        }
        let (entry_count, total_bytes) = scan_bin_usage(&dir);
        Ok(Self {
            dir,
            fingerprint,
            max_entries,
            max_bytes,
            entry_count,
            total_bytes,
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn entry_path(&self, key: &ProgramKey) -> PathBuf {
        self.dir.join(format!("{}.bin", key.hex()))
    }

    pub fn has_valid_entry(&self, key: &ProgramKey) -> bool {
        self.load(key).is_some()
    }

    pub fn load(&self, key: &ProgramKey) -> Option<CachedBinary> {
        if !self.fingerprint.supports_program_binary() {
            return None;
        }
        let path = self.entry_path(key);
        let raw = fs::read(&path).ok()?;
        match decode_binary(&raw) {
            Some(blob) if self.fingerprint.supports_format(blob.format) => Some(blob),
            _ => {
                let _ = fs::remove_file(&path);
                None
            }
        }
    }

    pub fn remove(&mut self, key: &ProgramKey) {
        let path = self.entry_path(key);
        if let Ok(meta) = fs::metadata(&path) {
            if fs::remove_file(&path).is_ok() {
                self.entry_count = self.entry_count.saturating_sub(1);
                self.total_bytes = self.total_bytes.saturating_sub(meta.len());
            }
        }
    }

    pub fn save(&mut self, key: &ProgramKey, format: u32, bytes: &[u8]) -> bool {
        if !self.fingerprint.supports_format(format) {
            return false;
        }
        let Some(encoded) = encode_binary(format, bytes) else {
            return false;
        };
        let path = self.entry_path(key);
        let replacing = fs::metadata(&path).ok().map(|m| m.len());
        let next_entries = if replacing.is_some() {
            self.entry_count
        } else {
            self.entry_count + 1
        };
        let next_bytes = self
            .total_bytes
            .saturating_sub(replacing.unwrap_or(0))
            .saturating_add(encoded.len() as u64);
        if next_entries > self.max_entries || next_bytes > self.max_bytes {
            return false;
        }
        if atomic_write(&path, &encoded).is_err() {
            return false;
        }
        self.entry_count = next_entries;
        self.total_bytes = next_bytes;
        true
    }

    pub fn stamp_path(&self) -> PathBuf {
        self.dir.join("precompile-stamp.v1")
    }

    pub fn check_corpus_stamp(&self, corpus_path: &Path) -> StampStatus {
        let Ok(corpus_digest) = sha256::file(corpus_path) else {
            return StampStatus::NeedsPrecompile("corpus unreadable");
        };
        let corpus_sha256 = sha256::hex(&corpus_digest);
        let Ok(text) = fs::read_to_string(self.stamp_path()) else {
            return StampStatus::NeedsPrecompile("stamp missing");
        };
        let Some(stamp) = PrecompileStamp::parse(&text) else {
            return StampStatus::NeedsPrecompile("stamp invalid");
        };
        if stamp.fingerprint != self.fingerprint.id() {
            return StampStatus::NeedsPrecompile("driver fingerprint changed");
        }
        if stamp.corpus_sha256 != corpus_sha256 {
            return StampStatus::NeedsPrecompile("corpus hash changed");
        }
        if stamp.total > 0 && stamp.failed == stamp.total {
            return StampStatus::NeedsPrecompile("previous precompile failed all entries");
        }
        StampStatus::UpToDate
    }

    pub fn write_corpus_stamp(
        &self,
        corpus_path: &Path,
        total: usize,
        compiled: usize,
        cached: usize,
        failed: usize,
    ) -> Result<(), String> {
        let corpus_digest = sha256::file(corpus_path)
            .map_err(|e| format!("hash shader corpus {}: {e}", corpus_path.display()))?;
        let stamp = PrecompileStamp {
            fingerprint: self.fingerprint.id(),
            corpus_sha256: sha256::hex(&corpus_digest),
            total,
            compiled,
            cached,
            failed,
        };
        atomic_write(&self.stamp_path(), stamp.format().as_bytes())
    }
}

#[derive(Default)]
struct Metrics {
    compile_calls: AtomicU64,
    compile_ns: AtomicU64,
    link_calls: AtomicU64,
    link_miss_ns: AtomicU64,
    binary_hits: AtomicU64,
    binary_hit_ns: AtomicU64,
    binary_saved: AtomicU64,
    binary_rejects: AtomicU64,
    corpus_recorded: AtomicU64,
    uncacheable_skips: AtomicU64,
}

struct RuntimeState {
    store: Option<DiskStore>,
    corpus: Option<(PathBuf, Corpus, bool)>,
    consecutive_rejects: AtomicU32,
    binary_disabled: AtomicBool,
    metrics: Metrics,
}

static CONFIG: OnceLock<Config> = OnceLock::new();
static RUNTIME: Mutex<Option<RuntimeState>> = Mutex::new(None);
static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

pub(super) fn configure(api: &HostApiV0) {
    let config = Config::from_host_api(api);
    let _ = CONFIG.set(config.clone());
    if config.active() {
        rudroid_common::diagnostic!(
            "[SDL] shader cache policy: enabled={} stats={} record_corpus={} dir={}",
            config.enabled,
            config.stats,
            config.record_corpus,
            config
                .root_dir
                .as_ref()
                .map_or_else(|| "<none>".to_owned(), |p| p.display().to_string())
        );
    }
}

pub(super) fn config() -> Config {
    CONFIG.get().cloned().unwrap_or_default()
}

pub(super) fn active() -> bool {
    CONFIG.get().is_some_and(Config::active)
}

pub(super) fn activate(fingerprint: DriverFingerprint) {
    let cfg = config();
    if !cfg.active() {
        return;
    }
    let store = if cfg.enabled {
        match cfg.root_dir.as_deref() {
            Some(root) if fingerprint.supports_program_binary() => {
                match DiskStore::open(root, fingerprint.clone(), cfg.max_entries, cfg.max_bytes) {
                    Ok(store) => {
                        rudroid_common::diagnostic!(
                            "[SDL] shader cache active: dir={} formats={} existing={}",
                            store.dir().display(),
                            fingerprint.binary_formats.len(),
                            store.entry_count
                        );
                        Some(store)
                    }
                    Err(error) => {
                        rudroid_common::error!("[SDL] {error}");
                        None
                    }
                }
            }
            Some(_) => {
                rudroid_common::diagnostic!(
                    "[SDL] shader cache idle: driver advertises 0 program binary formats"
                );
                None
            }
            None => {
                rudroid_common::diagnostic!(
                    "[SDL] shader cache idle: neither gpu.shaderCacheDir nor paths.android_cache is set"
                );
                None
            }
        }
    } else {
        None
    };

    let corpus = if cfg.record_corpus {
        cfg.corpus_path.as_ref().map(|path| {
            let existing = Corpus::load_file(path).unwrap_or_default();
            (path.clone(), existing, false)
        })
    } else {
        None
    };

    let mut slot = RUNTIME.lock().unwrap_or_else(|p| p.into_inner());
    *slot = Some(RuntimeState {
        store,
        corpus,
        consecutive_rejects: AtomicU32::new(0),
        binary_disabled: AtomicBool::new(false),
        metrics: Metrics::default(),
    });
}

pub(super) fn record_compile_ns(ns: u64) {
    let slot = RUNTIME.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(state) = slot.as_ref() {
        state.metrics.compile_calls.fetch_add(1, Ordering::Relaxed);
        state.metrics.compile_ns.fetch_add(ns, Ordering::Relaxed);
    }
}

pub(super) fn record_uncacheable_link(ns: u64) {
    let slot = RUNTIME.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(state) = slot.as_ref() {
        state.metrics.link_calls.fetch_add(1, Ordering::Relaxed);
        state.metrics.link_miss_ns.fetch_add(ns, Ordering::Relaxed);
        state.metrics.uncacheable_skips.fetch_add(1, Ordering::Relaxed);
    }
}

pub(super) fn lookup(key: &ProgramKey) -> Option<CachedBinary> {
    let slot = RUNTIME.lock().unwrap_or_else(|p| p.into_inner());
    let state = slot.as_ref()?;
    if state.binary_disabled.load(Ordering::Acquire) {
        return None;
    }
    state.store.as_ref()?.load(key)
}

pub(super) fn record_hit(ns: u64) {
    let slot = RUNTIME.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(state) = slot.as_ref() {
        state.consecutive_rejects.store(0, Ordering::Release);
        state.metrics.link_calls.fetch_add(1, Ordering::Relaxed);
        state.metrics.binary_hits.fetch_add(1, Ordering::Relaxed);
        state.metrics.binary_hit_ns.fetch_add(ns, Ordering::Relaxed);
    }
}

pub(super) fn record_reject(key: &ProgramKey) {
    let mut slot = RUNTIME.lock().unwrap_or_else(|p| p.into_inner());
    let Some(state) = slot.as_mut() else {
        return;
    };
    if let Some(store) = state.store.as_mut() {
        store.remove(key);
    }
    state.metrics.binary_rejects.fetch_add(1, Ordering::Relaxed);
    let streak = state.consecutive_rejects.fetch_add(1, Ordering::AcqRel) + 1;
    if streak >= MAX_CONSECUTIVE_REJECTS
        && !state.binary_disabled.swap(true, Ordering::AcqRel)
    {
        rudroid_common::error!(
            "[SDL] shader cache disabled for session after {streak} consecutive driver binary rejects"
        );
    }
}

pub(super) fn record_miss(
    program: &ProgramSource,
    key: &ProgramKey,
    ns: u64,
    binary: Option<(u32, &[u8])>,
) {
    let mut slot = RUNTIME.lock().unwrap_or_else(|p| p.into_inner());
    let Some(state) = slot.as_mut() else {
        return;
    };
    state.metrics.link_calls.fetch_add(1, Ordering::Relaxed);
    state.metrics.link_miss_ns.fetch_add(ns, Ordering::Relaxed);
    if !state.binary_disabled.load(Ordering::Acquire) {
        if let (Some(store), Some((format, bytes))) = (state.store.as_mut(), binary) {
            if store.save(key, format, bytes) {
                state.metrics.binary_saved.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    if let Some((_, corpus, dirty)) = state.corpus.as_mut() {
        if corpus.insert(program.clone()) {
            *dirty = true;
            state.metrics.corpus_recorded.fetch_add(1, Ordering::Relaxed);
        }
    }
}

pub(super) fn should_retrieve_binary() -> bool {
    let slot = RUNTIME.lock().unwrap_or_else(|p| p.into_inner());
    slot.as_ref().is_some_and(|s| {
        s.store.is_some() && !s.binary_disabled.load(Ordering::Acquire)
    })
}

pub(super) fn shutdown() {
    let state = RUNTIME.lock().unwrap_or_else(|p| p.into_inner()).take();
    let Some(state) = state else {
        return;
    };
    if let Some((path, corpus, dirty)) = &state.corpus {
        if *dirty {
            if let Err(error) = corpus.save_file(path) {
                rudroid_common::error!("[SDL] {error}");
            } else {
                rudroid_common::diagnostic!(
                    "[SDL] shader corpus saved: path={} entries={}",
                    path.display(),
                    corpus.len()
                );
            }
        }
    }
    let cfg = config();
    if cfg.stats {
        let m = &state.metrics;
        let compile_calls = m.compile_calls.load(Ordering::Relaxed);
        let compile_ms = m.compile_ns.load(Ordering::Relaxed) as f64 / 1_000_000.0;
        let link_calls = m.link_calls.load(Ordering::Relaxed);
        let link_miss_ms = m.link_miss_ns.load(Ordering::Relaxed) as f64 / 1_000_000.0;
        let hits = m.binary_hits.load(Ordering::Relaxed);
        let hit_ms = m.binary_hit_ns.load(Ordering::Relaxed) as f64 / 1_000_000.0;
        let saved = m.binary_saved.load(Ordering::Relaxed);
        let rejects = m.binary_rejects.load(Ordering::Relaxed);
        let recorded = m.corpus_recorded.load(Ordering::Relaxed);
        let uncacheable = m.uncacheable_skips.load(Ordering::Relaxed);
        let dir = state
            .store
            .as_ref()
            .map_or_else(|| "<disabled>".to_owned(), |s| s.dir().display().to_string());
        eprintln!(
            "[SDL] shader cache stats: compiles={compile_calls} ({compile_ms:.2}ms) links={link_calls} hits={hits} ({hit_ms:.2}ms) misses={} ({link_miss_ms:.2}ms) saved={saved} rejects={rejects} uncacheable={uncacheable} corpus_added={recorded} dir={dir}",
            link_calls.saturating_sub(hits)
        );
    }
}

fn update_len_str(h: &mut sha256::Sha256, value: &str) {
    h.update(&(value.len() as u32).to_le_bytes());
    h.update(value.as_bytes());
}

fn read_u32(raw: &[u8], cursor: &mut usize) -> Result<u32, String> {
    let end = cursor.checked_add(4).ok_or("shader corpus overflow")?;
    if end > raw.len() {
        return Err("truncated shader corpus".into());
    }
    let value = u32::from_le_bytes(raw[*cursor..end].try_into().unwrap());
    *cursor = end;
    Ok(value)
}

fn read_utf8(raw: &[u8], cursor: &mut usize, len: usize) -> Result<String, String> {
    let end = cursor.checked_add(len).ok_or("shader corpus overflow")?;
    if end > raw.len() {
        return Err("truncated shader corpus string".into());
    }
    let text = std::str::from_utf8(&raw[*cursor..end])
        .map_err(|_| "non-utf8 text in shader corpus".to_owned())?
        .to_owned();
    *cursor = end;
    Ok(text)
}

fn scan_bin_usage(dir: &Path) -> (usize, u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, 0);
    };
    let mut count = 0usize;
    let mut bytes = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("bin") {
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    count += 1;
                    bytes = bytes.saturating_add(meta.len());
                }
            }
        }
    }
    (count, bytes)
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("shader");
    let tmp = path.with_file_name(format!(".{name}.tmp.{pid}.{seq}"));
    let write_res = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(error) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(format!("write {}: {error}", path.display()));
    }
    if let Err(error) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("rename {}: {error}", path.display()));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/shader_cache.rs"]
mod tests;
