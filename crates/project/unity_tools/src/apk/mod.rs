//! INPUT:  plain Android `.apk` or split `.xapk`/PAD container path, ABI, disk work-dir and configurable limits
//! OUTPUT:  structured JSON inspection and transactional, Zip-Slip-safe, CRC-verified extraction (standard or PAD layout)
//! POS:    unifies Android APK/XAPK/PAD handling across Unity ports without touching Pack's ZIP/7z installer backend
#![forbid(unsafe_code)]

use crate::archive::zip::{ExtractLimits, ZipArchive};
use crate::json::Json;
use crate::sha256::{hex, sha256_file, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static STAGING_SEQ: AtomicU64 = AtomicU64::new(0);
const MAX_XAPK_MANIFEST_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadLayout {
    /// Extract manifest-declared Play Asset Delivery (PAD) splits under `assetpacks/<pack_id>/assets/*`.
    AssetPacks,
    /// Flat-merge all split `assets/*` into top-level `assets/*` (rejecting collisions).
    Flat,
}

#[derive(Debug, Clone, Default)]
pub struct InspectOptions {
    pub work_dir: Option<PathBuf>,
    pub limits: ExtractLimits,
}

#[derive(Debug, Clone)]
pub struct ExtractOptions {
    pub abi: String,
    pub preserve_apks: bool,
    /// When true, extract all non-wrong-ABI files from the base APK (e.g. `AndroidManifest.xml`,
    /// `classes.dex`, `META-INF/*`) in addition to `assets/*` and `lib/<abi>/*`.
    pub full_base: bool,
    pub pad_layout: PadLayout,
    pub work_dir: Option<PathBuf>,
    pub limits: ExtractLimits,
}

impl ExtractOptions {
    pub fn new(abi: impl Into<String>, preserve_apks: bool) -> Self {
        Self {
            abi: abi.into(),
            preserve_apks,
            full_base: false,
            pad_layout: PadLayout::AssetPacks,
            work_dir: None,
            limits: ExtractLimits::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SplitRole {
    Base,
    Config,
    AssetPack(String),
    Unknown,
}

impl SplitRole {
    fn as_str(&self) -> &'static str {
        match self {
            SplitRole::Base => "base",
            SplitRole::Config => "config",
            SplitRole::AssetPack(_) => "asset_pack",
            SplitRole::Unknown => "split",
        }
    }
}

#[derive(Debug, Default)]
struct XapkManifest {
    package_name: Option<String>,
    version_name: Option<String>,
    version_code: Option<String>,
    /// Map from inner `.apk` filename -> declared split `id` (e.g. `"base"`, `"config.arm64_v8a"`, `"UnityDataAssetPack"`).
    split_ids: BTreeMap<String, String>,
    /// Ordered list of declared split filenames from `split_apks` (used for deterministic processing order).
    split_order: Vec<String>,
}

fn validate_pack_id(id: &str) -> Result<(), String> {
    if id.is_empty()
        || id == "."
        || id == ".."
        || id.contains('/')
        || id.contains('\\')
        || id.contains('\0')
    {
        return Err(format!("unsafe PAD split id in manifest.json: {id:?}"));
    }
    Ok(())
}

fn read_xapk_manifest(outer: &mut ZipArchive) -> Result<Option<XapkManifest>, String> {
    let entry = outer
        .entries()
        .iter()
        .find(|e| !e.is_dir && e.name == "manifest.json")
        .cloned();
    let Some(entry) = entry else {
        return Ok(None);
    };
    let mut buf = Vec::new();
    outer.extract_to_writer(&entry, MAX_XAPK_MANIFEST_BYTES, &mut buf)?;
    let text = std::str::from_utf8(&buf)
        .map_err(|_| "XAPK manifest.json is not valid UTF-8".to_owned())?;
    let doc = Json::parse(text).map_err(|e| format!("invalid XAPK manifest.json: {e}"))?;

    let mut manifest = XapkManifest {
        package_name: doc.get("package_name").and_then(Json::as_str).map(str::to_owned),
        version_name: doc.get("version_name").and_then(Json::as_str).map(str::to_owned),
        version_code: doc
            .get("version_code")
            .and_then(|v| match v {
                Json::Str(s) => Some(s.clone()),
                Json::Int(n) => Some(n.to_string()),
                Json::Uint(n) => Some(n.to_string()),
                _ => None,
            }),
        split_ids: BTreeMap::new(),
        split_order: Vec::new(),
    };

    if let Some(splits) = doc.get("split_apks").and_then(Json::as_array) {
        for item in splits {
            if let (Some(file), Some(id)) = (
                item.get("file").and_then(Json::as_str),
                item.get("id").and_then(Json::as_str),
            ) {
                validate_pack_id(id)?;
                manifest.split_ids.insert(file.to_owned(), id.to_owned());
                manifest.split_order.push(file.to_owned());
            }
        }
    }
    Ok(Some(manifest))
}

fn is_config_split_id(id: &str) -> bool {
    id.starts_with("config.")
        || id.starts_with("split_config.")
        || id.contains(".config.")
}

fn classify_split(file_name: &str, manifest: Option<&XapkManifest>) -> SplitRole {
    if let Some(m) = manifest {
        if let Some(id) = m.split_ids.get(file_name) {
            if id == "base" {
                return SplitRole::Base;
            }
            if is_config_split_id(id) {
                return SplitRole::Config;
            }
            return SplitRole::AssetPack(id.clone());
        }
    }
    if file_name == "base.apk" {
        SplitRole::Base
    } else if is_config_split_id(file_name) {
        SplitRole::Config
    } else {
        SplitRole::Unknown
    }
}

#[derive(Debug)]
struct ApkScan {
    source_name: String,
    split_id: Option<String>,
    role: SplitRole,
    size_bytes: u64,
    sha256: String,
    abis: BTreeSet<String>,
    native_libs: BTreeSet<String>,
    has_il2cpp_metadata: bool,
    asset_count: usize,
    total_uncompressed_bytes: u64,
    payload_paths: Vec<String>,
}

fn scan_single_apk(
    path: &Path,
    source_name: String,
    split_id: Option<String>,
    role: SplitRole,
    max_entries: usize,
) -> Result<ApkScan, String> {
    let (sha256, size_bytes) =
        sha256_file(path).map_err(|e| format!("hash {}: {e}", path.display()))?;
    let archive = ZipArchive::open(path, max_entries)?;
    let mut abis = BTreeSet::new();
    let mut native_libs = BTreeSet::new();
    let mut has_il2cpp_metadata = false;
    let mut asset_count = 0usize;
    let mut total_uncompressed_bytes = 0u64;
    let mut payload_paths = Vec::new();

    for e in archive.entries() {
        if e.is_dir {
            continue;
        }
        total_uncompressed_bytes = total_uncompressed_bytes.saturating_add(e.uncompressed_size);
        if let Some(rest) = e.name.strip_prefix("lib/") {
            if let Some((abi, lib_name)) = rest.split_once('/') {
                if !abi.is_empty() && lib_name.ends_with(".so") {
                    abis.insert(abi.to_owned());
                    native_libs.insert(lib_name.to_owned());
                    payload_paths.push(e.name.clone());
                }
            }
        } else if e.name.starts_with("assets/") {
            asset_count += 1;
            let mapped = match &role {
                SplitRole::AssetPack(pack_id) => format!("assetpacks/{pack_id}/{}", e.name),
                _ => e.name.clone(),
            };
            payload_paths.push(mapped);
            if e.name.ends_with("global-metadata.dat") {
                has_il2cpp_metadata = true;
            }
        }
    }

    Ok(ApkScan {
        source_name,
        split_id,
        role,
        size_bytes,
        sha256,
        abis,
        native_libs,
        has_il2cpp_metadata,
        asset_count,
        total_uncompressed_bytes,
        payload_paths,
    })
}

pub fn detect_sdks_from_libs(libs: &BTreeSet<String>) -> Vec<String> {
    let mut sdks = Vec::new();
    if libs.contains("libfmod.so") || libs.contains("libfmodstudio.so") {
        sdks.push("fmod".to_owned());
    }
    if libs.contains("libxlua.so") {
        sdks.push("xlua".to_owned());
    }
    if libs.contains("lib_burst_generated.so") {
        sdks.push("unity_burst".to_owned());
    }
    if libs.contains("libanogs.so") || libs.contains("libanort.so") {
        sdks.push("anogs_anti_cheat_shell".to_owned());
    }
    sdks
}

fn is_xapk_container(archive: &ZipArchive) -> bool {
    archive
        .entries()
        .iter()
        .any(|e| !e.is_dir && e.name.ends_with(".apk") && !e.name.contains('/'))
}

fn ordered_inner_apks(
    outer: &ZipArchive,
    manifest: Option<&XapkManifest>,
) -> Vec<crate::archive::zip::ZipEntry> {
    let mut by_name: BTreeMap<String, crate::archive::zip::ZipEntry> = BTreeMap::new();
    let mut archive_order = Vec::new();
    for e in outer.entries() {
        if !e.is_dir && e.name.ends_with(".apk") && !e.name.contains('/') {
            archive_order.push(e.name.clone());
            by_name.insert(e.name.clone(), e.clone());
        }
    }
    let mut result = Vec::with_capacity(by_name.len());
    if let Some(m) = manifest {
        for name in &m.split_order {
            if let Some(entry) = by_name.remove(name) {
                result.push(entry);
            }
        }
    }
    for name in archive_order {
        if let Some(entry) = by_name.remove(&name) {
            result.push(entry);
        }
    }
    result
}

/// RAII temporary staging directory that removes itself automatically on any error path.
struct StagingDirGuard {
    path: PathBuf,
    committed: bool,
}

impl StagingDirGuard {
    fn create_in(parent: &Path, prefix: &str) -> Result<Self, String> {
        let pid = std::process::id();
        for _ in 0..1000u32 {
            let seq = STAGING_SEQ.fetch_add(1, Ordering::Relaxed);
            let candidate = parent.join(format!(".{prefix}-{pid}-{seq}"));
            if fs::create_dir(&candidate).is_ok() {
                return Ok(Self {
                    path: candidate,
                    committed: false,
                });
            }
        }
        Err(format!(
            "unable to create staging directory inside {}",
            parent.display()
        ))
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn mark_committed(&mut self) {
        self.committed = true;
    }
}

impl Drop for StagingDirGuard {
    fn drop(&mut self) {
        if !self.committed {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

/// RAII temp file guard so each XAPK split APK is removed immediately after processing.
struct TempFileGuard {
    path: PathBuf,
}

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Resolve a disk-backed work directory for XAPK inspect, avoiding `/tmp` tmpfs when possible.
fn create_inspect_work_dir(
    input: &Path,
    explicit_work_dir: Option<&Path>,
) -> Result<StagingDirGuard, String> {
    if let Some(dir) = explicit_work_dir {
        fs::create_dir_all(dir).map_err(|e| format!("mkdir work-dir {}: {e}", dir.display()))?;
        return StagingDirGuard::create_in(dir, "rudroid-xapk-inspect");
    }
    let input_parent = match input.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    if let Ok(guard) = StagingDirGuard::create_in(&input_parent, "rudroid-xapk-inspect") {
        return Ok(guard);
    }
    StagingDirGuard::create_in(&std::env::temp_dir(), "rudroid-xapk-inspect")
}

pub fn inspect_container(input: &Path) -> Result<Json, String> {
    inspect_container_with_options(input, &InspectOptions::default())
}

pub fn inspect_container_with_options(input: &Path, opts: &InspectOptions) -> Result<Json, String> {
    let limits = opts.limits;
    let (sha256, size_bytes) =
        sha256_file(input).map_err(|e| format!("hash {}: {e}", input.display()))?;
    let mut outer = ZipArchive::open(input, limits.max_entries)?;
    if !is_xapk_container(&outer) {
        let scan = scan_single_apk(
            input,
            input
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "base.apk".to_owned()),
            Some("base".to_owned()),
            SplitRole::Base,
            limits.max_entries,
        )?;
        let sdks = detect_sdks_from_libs(&scan.native_libs);
        return Ok(Json::Object(vec![
            ("container_kind".into(), Json::Str("apk".into())),
            ("path".into(), Json::Str(input.display().to_string())),
            ("size_bytes".into(), Json::Uint(size_bytes)),
            ("sha256".into(), Json::Str(sha256)),
            (
                "abis".into(),
                Json::Array(scan.abis.into_iter().map(Json::Str).collect()),
            ),
            (
                "native_libs".into(),
                Json::Array(scan.native_libs.into_iter().map(Json::Str).collect()),
            ),
            (
                "has_il2cpp_metadata".into(),
                Json::Bool(scan.has_il2cpp_metadata),
            ),
            ("asset_count".into(), Json::Uint(scan.asset_count as u64)),
            (
                "uncompressed_bytes".into(),
                Json::Uint(scan.total_uncompressed_bytes),
            ),
            (
                "detected_sdks".into(),
                Json::Array(sdks.into_iter().map(Json::Str).collect()),
            ),
            ("conflicts".into(), Json::Array(Vec::new())),
        ]));
    }

    let manifest = read_xapk_manifest(&mut outer)?;
    let tmp_guard = create_inspect_work_dir(input, opts.work_dir.as_deref())?;
    let mut split_entries = Vec::new();
    let mut all_abis = BTreeSet::new();
    let mut all_libs = BTreeSet::new();
    let mut has_meta = false;
    let mut total_assets = 0usize;
    let mut total_uncompressed = 0u64;
    let mut cumulative_split_bytes = 0u64;
    let mut path_owners: BTreeMap<String, String> = BTreeMap::new();
    let mut conflicts = Vec::new();

    let inner_apks = ordered_inner_apks(&outer, manifest.as_ref());

    for entry in &inner_apks {
        let remaining_cumulative = limits.max_total_bytes.saturating_sub(cumulative_split_bytes);
        if entry.uncompressed_size > limits.max_temp_bytes {
            return Err(format!(
                "split APK `{}` ({} bytes) exceeds temp budget ({} bytes); raise --max-temp-bytes if intended",
                entry.name, entry.uncompressed_size, limits.max_temp_bytes
            ));
        }
        if entry.uncompressed_size > remaining_cumulative {
            return Err(format!(
                "split APK `{}` ({} bytes) exceeds remaining cumulative budget ({} of {} bytes)",
                entry.name, entry.uncompressed_size, remaining_cumulative, limits.max_total_bytes
            ));
        }
        let split_cap = limits.max_temp_bytes.min(remaining_cumulative);

        let tmp_apk = tmp_guard.path().join(&entry.name);
        let _file_guard = TempFileGuard::new(tmp_apk.clone());
        let mut out = File::create(&tmp_apk)
            .map_err(|e| format!("create temp {}: {e}", tmp_apk.display()))?;
        let written = outer.extract_to_writer(entry, split_cap, &mut out)?;
        drop(out);
        cumulative_split_bytes = cumulative_split_bytes
            .checked_add(written)
            .ok_or("cumulative split APK size overflow")?;

        let split_id = manifest
            .as_ref()
            .and_then(|m| m.split_ids.get(&entry.name).cloned());
        let role = classify_split(&entry.name, manifest.as_ref());
        let scan = scan_single_apk(&tmp_apk, entry.name.clone(), split_id, role, limits.max_entries)?;
        drop(_file_guard);

        for rel in &scan.payload_paths {
            if let Some(prev) = path_owners.get(rel) {
                conflicts.push(Json::Object(vec![
                    ("path".into(), Json::Str(rel.clone())),
                    ("first_split".into(), Json::Str(prev.clone())),
                    ("duplicate_split".into(), Json::Str(scan.source_name.clone())),
                ]));
            } else {
                path_owners.insert(rel.clone(), scan.source_name.clone());
            }
        }
        all_abis.extend(scan.abis.iter().cloned());
        all_libs.extend(scan.native_libs.iter().cloned());
        has_meta |= scan.has_il2cpp_metadata;
        total_assets += scan.asset_count;
        total_uncompressed = total_uncompressed.saturating_add(scan.total_uncompressed_bytes);

        let mut split_obj = vec![
            ("name".into(), Json::Str(scan.source_name)),
            ("role".into(), Json::Str(scan.role.as_str().into())),
            ("size_bytes".into(), Json::Uint(scan.size_bytes)),
            ("sha256".into(), Json::Str(scan.sha256)),
            (
                "abis".into(),
                Json::Array(scan.abis.into_iter().map(Json::Str).collect()),
            ),
            ("asset_count".into(), Json::Uint(scan.asset_count as u64)),
            (
                "uncompressed_bytes".into(),
                Json::Uint(scan.total_uncompressed_bytes),
            ),
            (
                "has_il2cpp_metadata".into(),
                Json::Bool(scan.has_il2cpp_metadata),
            ),
        ];
        if let Some(id) = scan.split_id {
            split_obj.insert(1, ("id".into(), Json::Str(id)));
        }
        split_entries.push(Json::Object(split_obj));
    }
    let sdks = detect_sdks_from_libs(&all_libs);
    let mut root_obj = vec![
        ("container_kind".into(), Json::Str("xapk".into())),
        ("path".into(), Json::Str(input.display().to_string())),
        ("size_bytes".into(), Json::Uint(size_bytes)),
        ("sha256".into(), Json::Str(sha256)),
    ];
    if let Some(ref m) = manifest {
        if let Some(ref pkg) = m.package_name {
            root_obj.push(("package_name".into(), Json::Str(pkg.clone())));
        }
        if let Some(ref vn) = m.version_name {
            root_obj.push(("version_name".into(), Json::Str(vn.clone())));
        }
        if let Some(ref vc) = m.version_code {
            root_obj.push(("version_code".into(), Json::Str(vc.clone())));
        }
    }
    root_obj.extend(vec![
        ("splits".into(), Json::Array(split_entries)),
        (
            "abis".into(),
            Json::Array(all_abis.into_iter().map(Json::Str).collect()),
        ),
        (
            "native_libs".into(),
            Json::Array(all_libs.into_iter().map(Json::Str).collect()),
        ),
        ("has_il2cpp_metadata".into(), Json::Bool(has_meta)),
        ("asset_count".into(), Json::Uint(total_assets as u64)),
        ("uncompressed_bytes".into(), Json::Uint(total_uncompressed)),
        (
            "detected_sdks".into(),
            Json::Array(sdks.into_iter().map(Json::Str).collect()),
        ),
        ("conflicts".into(), Json::Array(conflicts)),
    ]);
    Ok(Json::Object(root_obj))
}

struct ExtractStats {
    files_extracted: usize,
    bytes_extracted: u64,
    abi_libs_extracted: usize,
}

#[allow(clippy::too_many_arguments)]
fn extract_apk_members(
    apk_path: &Path,
    source_apk_name: &str,
    role: &SplitRole,
    dest: &Path,
    abi: &str,
    full_base: bool,
    pad_layout: PadLayout,
    limits: ExtractLimits,
    seen_outputs: &mut BTreeMap<String, String>,
    stats: &mut ExtractStats,
) -> Result<(), String> {
    let mut archive = ZipArchive::open(apk_path, limits.max_entries)?;
    let lib_prefix = format!("lib/{abi}/");
    let entries: Vec<_> = archive.entries().to_vec();
    for entry in &entries {
        if entry.is_dir {
            continue;
        }
        let is_any_lib = entry.name.starts_with("lib/");
        let is_target_lib = entry.name.starts_with(&lib_prefix);
        let is_asset = entry.name.starts_with("assets/");

        // Determine destination relative path according to split role and options.
        let target_rel: String = match role {
            SplitRole::AssetPack(pack_id) => {
                if is_target_lib {
                    // Feature/non-config splits can still carry native ABI libraries; never drop them.
                    entry.name.clone()
                } else if is_asset {
                    match pad_layout {
                        PadLayout::AssetPacks => format!("assetpacks/{pack_id}/{}", entry.name),
                        PadLayout::Flat => entry.name.clone(),
                    }
                } else {
                    continue;
                }
            }
            SplitRole::Base if full_base => {
                // Full base extraction keeps manifests, DEX, signatures, assets and target ABI libs,
                // while still excluding wrong-ABI native libraries.
                if is_any_lib && !is_target_lib {
                    continue;
                }
                entry.name.clone()
            }
            _ => {
                if !is_target_lib && !is_asset {
                    continue;
                }
                entry.name.clone()
            }
        };

        if let Some(prev_apk) = seen_outputs.insert(target_rel.clone(), source_apk_name.to_owned())
        {
            return Err(format!(
                "cross-split duplicate resource `{}`: already extracted from `{}`, also present in `{}`",
                target_rel, prev_apk, source_apk_name
            ));
        }

        // Pre-write budget enforcement: check per-member cap and remaining total budget
        // BEFORE creating the target file or streaming a single byte.
        let remaining = limits.max_total_bytes.saturating_sub(stats.bytes_extracted);
        if entry.uncompressed_size > limits.max_member_bytes {
            return Err(format!(
                "entry `{}` ({} bytes) exceeds per-member limit ({} bytes); raise --max-member-bytes if intended",
                entry.name, entry.uncompressed_size, limits.max_member_bytes
            ));
        }
        if entry.uncompressed_size > remaining {
            return Err(format!(
                "entry `{}` ({} bytes) exceeds remaining total budget ({} of {} bytes); raise --max-total-bytes if intended",
                entry.name, entry.uncompressed_size, remaining, limits.max_total_bytes
            ));
        }
        let effective_cap = limits.max_member_bytes.min(remaining);

        let target = dest.join(&target_rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        }
        let mut out = File::create(&target)
            .map_err(|e| format!("create {}: {e}", target.display()))?;
        let n = archive.extract_to_writer(entry, effective_cap, &mut out)?;
        stats.bytes_extracted = stats
            .bytes_extracted
            .checked_add(n)
            .ok_or("total extracted byte overflow")?;
        if stats.bytes_extracted > limits.max_total_bytes {
            return Err(format!(
                "total extracted bytes exceeded cap ({})",
                limits.max_total_bytes
            ));
        }
        stats.files_extracted += 1;
        if is_target_lib {
            stats.abi_libs_extracted += 1;
        }
    }
    Ok(())
}

fn sorted_dir_entries(dir: &Path) -> Result<Vec<fs::DirEntry>, String> {
    let mut items: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("read_dir {}: {e}", dir.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("dir entry {}: {e}", dir.display()))?;
    items.sort_by_key(|e| e.file_name());
    Ok(items)
}

fn ensure_no_target_collisions(src: &Path, dst: &Path) -> Result<(), String> {
    for entry in sorted_dir_entries(src)? {
        let src_p = entry.path();
        let dst_p = dst.join(entry.file_name());
        if src_p.is_dir() {
            if dst_p.exists() {
                if !dst_p.is_dir() {
                    return Err(format!(
                        "destination path conflict (expected dir, found file): {}",
                        dst_p.display()
                    ));
                }
                ensure_no_target_collisions(&src_p, &dst_p)?;
            }
        } else if dst_p.exists() {
            return Err(format!(
                "refusing to overwrite existing file in output dir: {}",
                dst_p.display()
            ));
        }
    }
    Ok(())
}

/// Transaction journal recording every entry moved into an existing `out_dir` so any mid-publish
/// failure (e.g. `EXDEV`, permission error) rolls back cleanly while preserving user files.
struct PublishJournal {
    moved: Vec<(PathBuf, PathBuf)>,
}

impl PublishJournal {
    fn new() -> Self {
        Self { moved: Vec::new() }
    }

    fn rollback(self) {
        for (src, dst) in self.moved.into_iter().rev() {
            if fs::rename(&dst, &src).is_err() {
                if dst.is_dir() {
                    let _ = fs::remove_dir_all(&dst);
                } else {
                    let _ = fs::remove_file(&dst);
                }
            }
        }
    }
}

fn move_tree_transactional<F>(
    src: &Path,
    dst: &Path,
    journal: &mut PublishJournal,
    mover: &mut F,
) -> Result<(), String>
where
    F: FnMut(&Path, &Path) -> std::io::Result<()>,
{
    for entry in sorted_dir_entries(src)? {
        let src_p = entry.path();
        let dst_p = dst.join(entry.file_name());
        if !dst_p.exists() {
            mover(&src_p, &dst_p).map_err(|e| {
                format!(
                    "publish {} -> {}: {e}",
                    src_p.display(),
                    dst_p.display()
                )
            })?;
            journal.moved.push((src_p, dst_p));
        } else if src_p.is_dir() && dst_p.is_dir() {
            move_tree_transactional(&src_p, &dst_p, journal, mover)?;
        } else {
            return Err(format!(
                "refusing to overwrite existing destination path: {}",
                dst_p.display()
            ));
        }
    }
    Ok(())
}

/// Publish `staging_dir` into an already-existing `out_dir` transactionally using `mover`.
/// Exposed for deterministic fault-injection rollback testing.
#[doc(hidden)]
pub fn publish_into_existing_dir_with_mover<F>(
    staging_dir: &Path,
    out_dir: &Path,
    mut mover: F,
) -> Result<(), String>
where
    F: FnMut(&Path, &Path) -> std::io::Result<()>,
{
    ensure_no_target_collisions(staging_dir, out_dir)?;
    let mut journal = PublishJournal::new();
    if let Err(err) = move_tree_transactional(staging_dir, out_dir, &mut journal, &mut mover) {
        journal.rollback();
        return Err(err);
    }
    Ok(())
}

fn publish_staging(
    mut staging: StagingDirGuard,
    out_dir: &Path,
    out_existed: bool,
) -> Result<(), String> {
    if !out_existed {
        fs::rename(staging.path(), out_dir).map_err(|e| {
            format!(
                "atomic publish {} -> {}: {e}",
                staging.path().display(),
                out_dir.display()
            )
        })?;
        staging.mark_committed();
        return Ok(());
    }

    publish_into_existing_dir_with_mover(staging.path(), out_dir, |s, d| fs::rename(s, d))?;
    Ok(())
}

pub fn extract_container(
    input: &Path,
    out_dir: &Path,
    abi: &str,
    preserve_apks: bool,
) -> Result<Json, String> {
    extract_container_with_options(input, out_dir, &ExtractOptions::new(abi, preserve_apks))
}

/// Transactionally extract an APK or XAPK/PAD container into `out_dir`, optionally preserving
/// original APK bytes + `apks/source.json`.
pub fn extract_container_with_options(
    input: &Path,
    out_dir: &Path,
    opts: &ExtractOptions,
) -> Result<Json, String> {
    let abi = opts.abi.as_str();
    let preserve_apks = opts.preserve_apks;
    let limits = opts.limits;

    if abi.is_empty() || abi.contains('/') || abi.contains("..") {
        return Err(format!("invalid ABI selector: {abi:?}"));
    }
    let out_existed = out_dir.exists();
    if out_existed && !out_dir.is_dir() {
        return Err(format!(
            "output path exists and is not a directory: {}",
            out_dir.display()
        ));
    }

    let (input_sha, input_size) =
        sha256_file(input).map_err(|e| format!("hash {}: {e}", input.display()))?;
    let mut outer = ZipArchive::open(input, limits.max_entries)?;

    let staging = if out_existed {
        StagingDirGuard::create_in(out_dir, "rudroid-extract-staging")?
    } else {
        let out_parent = match out_dir.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => PathBuf::from("."),
        };
        fs::create_dir_all(&out_parent)
            .map_err(|e| format!("mkdir {}: {e}", out_parent.display()))?;
        StagingDirGuard::create_in(&out_parent, "rudroid-extract-staging")?
    };

    let mut stats = ExtractStats {
        files_extracted: 0,
        bytes_extracted: 0,
        abi_libs_extracted: 0,
    };
    let mut seen_outputs: BTreeMap<String, String> = BTreeMap::new();
    let mut preserved = Vec::new();
    let kind;
    let preservation_label;

    if !is_xapk_container(&outer) {
        kind = "apk";
        preservation_label = "original-apk-container-bytes";
        let apk_name = input
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "base.apk".to_owned());
        extract_apk_members(
            input,
            &apk_name,
            &SplitRole::Base,
            staging.path(),
            abi,
            opts.full_base,
            opts.pad_layout,
            limits,
            &mut seen_outputs,
            &mut stats,
        )?;
        if preserve_apks {
            let apks_dir = staging.path().join("apks");
            fs::create_dir_all(&apks_dir)
                .map_err(|e| format!("mkdir {}: {e}", apks_dir.display()))?;
            let target = apks_dir.join("base.apk");
            fs::copy(input, &target)
                .map_err(|e| format!("preserve {}: {e}", target.display()))?;
            preserved.push(Json::Object(vec![
                ("sha256".into(), Json::Str(input_sha.clone())),
                ("size_bytes".into(), Json::Uint(input_size)),
                ("source".into(), Json::Str(apk_name)),
                ("target".into(), Json::Str("apks/base.apk".into())),
            ]));
        }
    } else {
        kind = "xapk";
        preservation_label = "original-xapk-container-bytes";
        let manifest = read_xapk_manifest(&mut outer)?;
        let inner_apks = ordered_inner_apks(&outer, manifest.as_ref());

        let split_scratch_guard;
        let inner_dir = if preserve_apks {
            let apks_dir = staging.path().join("apks");
            fs::create_dir_all(&apks_dir)
                .map_err(|e| format!("mkdir {}: {e}", apks_dir.display()))?;
            split_scratch_guard = None;
            apks_dir
        } else {
            let scratch_parent = match opts.work_dir.as_deref() {
                Some(w) => {
                    fs::create_dir_all(w)
                        .map_err(|e| format!("mkdir work-dir {}: {e}", w.display()))?;
                    w.to_path_buf()
                }
                None => staging.path().to_path_buf(),
            };
            let g = StagingDirGuard::create_in(&scratch_parent, "rudroid-xapk-split")?;
            let p = g.path().to_path_buf();
            split_scratch_guard = Some(g);
            p
        };

        let mut cumulative_split_bytes = 0u64;
        for entry in &inner_apks {
            let role = classify_split(&entry.name, manifest.as_ref());
            let split_limit = if preserve_apks {
                limits.max_total_bytes.saturating_sub(cumulative_split_bytes)
            } else {
                limits.max_temp_bytes
            };
            if entry.uncompressed_size > split_limit {
                return Err(format!(
                    "split APK `{}` ({} bytes) exceeds {} budget ({} bytes)",
                    entry.name,
                    entry.uncompressed_size,
                    if preserve_apks { "preserved" } else { "temp" },
                    split_limit
                ));
            }

            // Standardize preserved base split filename to `apks/base.apk`.
            let preserved_filename = if preserve_apks && role == SplitRole::Base {
                "base.apk".to_owned()
            } else {
                entry.name.clone()
            };
            let apk_file = inner_dir.join(&preserved_filename);
            let temp_guard = if preserve_apks {
                None
            } else {
                Some(TempFileGuard::new(apk_file.clone()))
            };

            let mut f = File::create(&apk_file)
                .map_err(|e| format!("create {}: {e}", apk_file.display()))?;
            let mut hashing = HashingWriter::new(&mut f);
            let bytes = outer.extract_to_writer(entry, split_limit, &mut hashing)?;
            let digest = hashing.finish_hex();
            drop(f);

            cumulative_split_bytes = cumulative_split_bytes
                .checked_add(bytes)
                .ok_or("cumulative split APK size overflow")?;

            extract_apk_members(
                &apk_file,
                &entry.name,
                &role,
                staging.path(),
                abi,
                opts.full_base,
                opts.pad_layout,
                limits,
                &mut seen_outputs,
                &mut stats,
            )?;

            drop(temp_guard);

            if preserve_apks {
                preserved.push(Json::Object(vec![
                    ("sha256".into(), Json::Str(digest)),
                    ("size_bytes".into(), Json::Uint(bytes)),
                    ("source".into(), Json::Str(entry.name.clone())),
                    (
                        "target".into(),
                        Json::Str(format!("apks/{preserved_filename}")),
                    ),
                ]));
            }
        }
        drop(split_scratch_guard);
    }

    if stats.abi_libs_extracted == 0 {
        return Err(format!(
            "no native libraries found for ABI `{abi}` inside {}",
            input.display()
        ));
    }

    if preserve_apks {
        let receipt = Json::Object(vec![
            ("containers".into(), Json::Array(preserved)),
            (
                "input".into(),
                Json::Object(vec![
                    ("sha256".into(), Json::Str(input_sha.clone())),
                    ("size_bytes".into(), Json::Uint(input_size)),
                ]),
            ),
            (
                "preservation".into(),
                Json::Str(preservation_label.into()),
            ),
        ]);
        let receipt_path = staging.path().join("apks").join("source.json");
        fs::write(&receipt_path, receipt.to_pretty_string())
            .map_err(|e| format!("write {}: {e}", receipt_path.display()))?;
    }

    publish_staging(staging, out_dir, out_existed)?;

    Ok(Json::Object(vec![
        ("container_kind".into(), Json::Str(kind.into())),
        ("abi".into(), Json::Str(abi.into())),
        ("output_dir".into(), Json::Str(out_dir.display().to_string())),
        (
            "files_extracted".into(),
            Json::Uint(stats.files_extracted as u64),
        ),
        (
            "abi_libs_extracted".into(),
            Json::Uint(stats.abi_libs_extracted as u64),
        ),
        ("bytes_extracted".into(), Json::Uint(stats.bytes_extracted)),
        ("preserved_apks".into(), Json::Bool(preserve_apks)),
    ]))
}

struct HashingWriter<'a, W: Write> {
    inner: &'a mut W,
    hasher: Sha256,
}

impl<'a, W: Write> HashingWriter<'a, W> {
    fn new(inner: &'a mut W) -> Self {
        Self {
            inner,
            hasher: Sha256::new(),
        }
    }
    fn finish_hex(self) -> String {
        hex(&self.hasher.finish())
    }
}

impl<W: Write> Write for HashingWriter<'_, W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hasher.update(&buf[..n]);
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}
