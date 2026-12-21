//! INPUT:  HostApiV0 `[lua_plugin]` keys and `[paths].game_files`
//! OUTPUT:  validated `LuaPluginConfig` (paths, memory cap, instruction budget)
//! POS:    zero-unsafe config parser; empty script list guarantees zero Lua VM creation
#![forbid(unsafe_code)]

use rudroid_common::host_api::HostApiV0;
use std::ffi::CString;
use std::path::{Path, PathBuf};

pub const DEFAULT_MEMORY_LIMIT_KIB: usize = 2048;
pub const MIN_MEMORY_LIMIT_KIB: usize = 128;
pub const MAX_MEMORY_LIMIT_KIB: usize = 16384;
pub const DEFAULT_INSTRUCTION_LIMIT: i32 = 200_000;
pub const MIN_INSTRUCTION_LIMIT: i32 = 1_000;
pub const MAX_INSTRUCTION_LIMIT: i32 = 5_000_000;
pub const MAX_SCRIPTS: usize = 16;
pub const MAX_SCRIPT_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LuaPluginConfig {
    pub scripts: Vec<PathBuf>,
    pub memory_limit_bytes: usize,
    pub instruction_limit: i32,
}

impl LuaPluginConfig {
    /// Returns `None` when disabled or when no script is configured (zero-VM fast path).
    pub fn from_host_api(api: &HostApiV0) -> Option<Self> {
        if !api.config_bool(c"lua_plugin.enabled", true) {
            return None;
        }
        let game_files = api.config_path(c"paths.game_files");
        let base_dir = game_files.as_deref().map(Path::new);
        let mut scripts = Vec::new();
        if let Some(single) = api.config_path(c"lua_plugin.script") {
            if let Some(path) = resolve_script_path(&single, base_dir) {
                scripts.push(path);
            }
        }
        let count = (api.config_len(c"lua_plugin.scripts") as usize).min(MAX_SCRIPTS);
        for index in 0..count {
            if scripts.len() >= MAX_SCRIPTS {
                break;
            }
            if let Ok(key) = CString::new(format!("lua_plugin.scripts.{index}")) {
                if let Some(raw) = api.config_path(&key) {
                    if let Some(path) = resolve_script_path(&raw, base_dir) {
                        if !scripts.contains(&path) {
                            scripts.push(path);
                        }
                    }
                }
            }
        }
        if scripts.is_empty() {
            return None;
        }
        let mem_kib = api
            .config_i64(c"lua_plugin.memory_limit_kib", DEFAULT_MEMORY_LIMIT_KIB as i64)
            .clamp(MIN_MEMORY_LIMIT_KIB as i64, MAX_MEMORY_LIMIT_KIB as i64)
            as usize;
        let inst_limit = api
            .config_i64(
                c"lua_plugin.instruction_limit",
                i64::from(DEFAULT_INSTRUCTION_LIMIT),
            )
            .clamp(
                i64::from(MIN_INSTRUCTION_LIMIT),
                i64::from(MAX_INSTRUCTION_LIMIT),
            ) as i32;
        Some(Self {
            scripts,
            memory_limit_bytes: mem_kib * 1024,
            instruction_limit: inst_limit,
        })
    }
}

pub fn resolve_script_path(raw: &str, base_dir: Option<&Path>) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        return Some(path.to_path_buf());
    }
    // Reject parent traversal on relative paths.
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return None;
    }
    match base_dir {
        Some(base) if !base.as_os_str().is_empty() => Some(base.join(path)),
        _ => Some(path.to_path_buf()),
    }
}
