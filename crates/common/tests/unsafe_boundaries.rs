//! INPUT:  every workspace `src/**/*.rs` file under `crates/`
//! OUTPUT:  failures naming any JNI table read or Host API fn-pointer call outside its wrapper
//! POS:    keeps JNI slots in jni_env.rs and Host API calls behind HostApiV0 methods

use std::path::{Path, PathBuf};

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "target" && name != "tests" && name != ".git" && name != ".scratch" {
                sources(&path, out);
            }
        } else if name.ends_with(".rs") && path.components().any(|c| c.as_os_str() == "src") {
            out.push(path);
        }
    }
}

fn workspace_sources() -> Vec<(String, String)> {
    let root = std::env::var_os("RUDROID_TEST_WORKSPACE_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .to_path_buf()
        });
    let mut files = Vec::new();
    sources(&root, &mut files);
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let rel = path
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            (rel, std::fs::read_to_string(&path).unwrap())
        })
        .collect()
}

/// Mentions of the `function_slot` identifier: every JNI table read goes
/// through it (directly or via a `function_slot as slot` alias).
fn slot_reads(text: &str) -> usize {
    text.match_indices("function_slot")
        .filter(|(at, _)| {
            let before = text[..*at].chars().last();
            let after = text[at + "function_slot".len()..].chars().next();
            !before.is_some_and(|c| c.is_alphanumeric() || c == '_')
                && !after.is_some_and(|c| c.is_alphanumeric() || c == '_')
        })
        .count()
}

#[test]
fn jni_tables_are_read_only_through_jni_env() {
    // The VM itself builds the tables; jni_env.rs is the one reader.
    let allowed = ["common/src/jni_env.rs", "common/src/jni_abi.rs"];
    let offenders: Vec<String> = workspace_sources()
        .into_iter()
        .filter(|(rel, _)| {
            !allowed.contains(&rel.as_str()) && !rel.starts_with("capability/android/jni_vm/")
        })
        .filter_map(|(rel, text)| {
            let reads = slot_reads(&text);
            (reads > 0).then(|| format!("{rel}: {reads}"))
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "use rudroid_common::jni_env::{{JniEnv, JavaVm}} instead of JNI table reads: {offenders:?}"
    );
}

#[test]
fn host_api_entries_are_called_through_its_methods() {
    // Entries with a safe HostApiV0 method.
    let wrapped = [
        "config_get_bool",
        "config_get_i64",
        "config_get_f64",
        "config_get_string",
        "config_array_size",
        "log",
        "so_symbol",
        "so_symbol_all",
        "shared_vm",
        "fire_module_event",
        "register_module_loaded",
        "register_android_hooks",
        "register_engine_profile",
        "register_audio_policy",
        "register_catalog_provider",
        "register_after_main_jni",
        "register_shared_vm",
        "catalog_query_int",
        "catalog_query_bool",
        "asset_query",
        "enable_asset_packs",
        "register_log_sink",
        "has_capability",
        "register_service",
        "query_service",
        "register_file_overlay",
        "config_set_string",
    ];
    // host_api.rs implements the methods; the loader implements the table.
    let offenders: Vec<String> = workspace_sources()
        .into_iter()
        .filter(|(rel, _)| {
            rel != "common/src/host_api.rs"
                && !rel.starts_with("project/unity_loader/")
                && !rel.starts_with("host/")
        })
        .flat_map(|(rel, text)| {
            wrapped
                .iter()
                .filter(|entry| {
                    text.contains(&format!("api.{entry})("))
                        || text.contains(&format!("host.{entry})("))
                })
                .map(|entry| format!("{rel}: {entry}"))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "call the HostApiV0 method (config_bool, log_line, guest_symbol, java_vm, ...) instead: {offenders:?}"
    );
}

#[test]
fn the_scanner_sees_every_table_read() {
    assert_eq!(
        slot_reads("rudroid_common::jni_abi::function_slot::<F>(env, 6)"),
        1
    );
    assert_eq!(
        slot_reads("pub use rudroid_common::jni_abi::function_slot as slot;"),
        1,
        "alias import"
    );
    assert_eq!(
        slot_reads("slot(guest).load(); fn slot(&self) {} my_function_slot()"),
        0,
        "unrelated names"
    );
}
