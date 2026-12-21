//! INPUT:  unpacked Unity game directory containing `lib/*.so`, `assets/`, and optional `global-metadata.dat`
//! OUTPUT:  structured JSON analysis bundle (`game.json`, `capabilities.json`, `assemblies.json`, `classes.json`, `methods.json`, `fields.json`)
//! POS:    native Rust counterpart to `tools/rudroid_sdk.py inspect`, runnable without Python on both host and ARM64 handheld
#![forbid(unsafe_code)]

use crate::apk::detect_sdks_from_libs;
use crate::json::Json;
use crate::sha256::sha256_file;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const IL2CPP_METADATA_MAGIC: u32 = 0xFAB1_1BAF;

#[derive(Debug)]
pub struct MetadataReport {
    pub status: String,
    pub version: Option<u32>,
    pub sha256: Option<String>,
    pub assemblies: Vec<Json>,
    pub classes: Vec<Json>,
    pub methods: Vec<Json>,
    pub fields: Vec<Json>,
}

fn read_u32_le(data: &[u8], off: usize) -> Option<u32> {
    let slice = data.get(off..off + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_i32_le(data: &[u8], off: usize) -> Option<i32> {
    let slice = data.get(off..off + 4)?;
    Some(i32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_u16_le(data: &[u8], off: usize) -> Option<u16> {
    let slice = data.get(off..off + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_cstr(blob: &[u8], base: usize, index: i32) -> String {
    if index < 0 {
        return String::new();
    }
    let Some(start) = base.checked_add(index as usize) else {
        return String::new();
    };
    if start >= blob.len() {
        return String::new();
    }
    let rest = &blob[start..];
    let len = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
    String::from_utf8_lossy(&rest[..len]).into_owned()
}

/// Read-only parser for standard unencrypted Unity `global-metadata.dat` (v24..=v31).
pub fn parse_il2cpp_metadata(path: &Path) -> Result<MetadataReport, String> {
    let (sha, _) = sha256_file(path).map_err(|e| format!("hash {}: {e}", path.display()))?;
    let data = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    if data.len() < 256 {
        return Ok(MetadataReport {
            status: "invalid".to_owned(),
            version: None,
            sha256: Some(sha),
            assemblies: Vec::new(),
            classes: Vec::new(),
            methods: Vec::new(),
            fields: Vec::new(),
        });
    }
    let magic = read_u32_le(&data, 0).unwrap_or(0);
    let version = read_u32_le(&data, 4).unwrap_or(0);
    if magic != IL2CPP_METADATA_MAGIC {
        return Ok(MetadataReport {
            status: "unrecognized".to_owned(),
            version: None,
            sha256: Some(sha),
            assemblies: Vec::new(),
            classes: Vec::new(),
            methods: Vec::new(),
            fields: Vec::new(),
        });
    }
    if !(24..=31).contains(&version) {
        return Ok(MetadataReport {
            status: "unsupported_version".to_owned(),
            version: Some(version),
            sha256: Some(sha),
            assemblies: Vec::new(),
            classes: Vec::new(),
            methods: Vec::new(),
            fields: Vec::new(),
        });
    }

    let pair = |off: usize| -> (i32, i32) {
        (
            read_i32_le(&data, off).unwrap_or(-1),
            read_i32_le(&data, off + 4).unwrap_or(-1),
        )
    };
    let (str_off, str_size) = pair(24);
    let (methods_off, methods_size) = pair(48);
    let (fields_off, fields_size) = pair(96);
    let (types_off, types_size) = pair(160);
    let (images_off, images_size) = pair(168);

    let in_bounds = |off: i32, size: i32| -> Option<(usize, usize)> {
        if off < 0 || size < 0 {
            return None;
        }
        let o = off as usize;
        let s = size as usize;
        let end = o.checked_add(s)?;
        if end <= data.len() {
            Some((o, s))
        } else {
            None
        }
    };

    let (
        Some((str_off, str_size)),
        Some((methods_off, methods_size)),
        Some((fields_off, fields_size)),
        Some((types_off, types_size)),
        Some((images_off, images_size)),
    ) = (
        in_bounds(str_off, str_size),
        in_bounds(methods_off, methods_size),
        in_bounds(fields_off, fields_size),
        in_bounds(types_off, types_size),
        in_bounds(images_off, images_size),
    )
    else {
        return Ok(MetadataReport {
            status: "partial".to_owned(),
            version: Some(version),
            sha256: Some(sha),
            assemblies: Vec::new(),
            classes: Vec::new(),
            methods: Vec::new(),
            fields: Vec::new(),
        });
    };

    let img_stride = 40usize;
    let field_stride = 12usize;
    // Unity 6 (metadata v31) added `uint32_t returnParameterToken` at +12 in Il2CppMethodDefinition,
    // expanding stride from 32 to 36 bytes. Check 36 before 32 on v31+ because 36*8k is also divisible by 32.
    let method_stride = if version >= 31 && methods_size % 36 == 0 {
        36usize
    } else if methods_size % 32 == 0 {
        32usize
    } else if methods_size % 56 == 0 {
        56usize
    } else {
        0usize
    };

    let mut type_stride = 0usize;
    for cand in [88usize, 92, 96, 100, 104] {
        if types_size > 0 && types_size % cand == 0 {
            let n_idx = read_i32_le(&data, types_off).unwrap_or(-1);
            let ns_idx = read_i32_le(&data, types_off + 4).unwrap_or(-1);
            if n_idx >= 0
                && (n_idx as usize) < str_size
                && ns_idx >= 0
                && (ns_idx as usize) < str_size
            {
                type_stride = cand;
                break;
            }
        }
    }

    if images_size % img_stride != 0
        || fields_size % field_stride != 0
        || method_stride == 0
        || type_stride == 0
    {
        return Ok(MetadataReport {
            status: "partial".to_owned(),
            version: Some(version),
            sha256: Some(sha),
            assemblies: Vec::new(),
            classes: Vec::new(),
            methods: Vec::new(),
            fields: Vec::new(),
        });
    }

    let mut assemblies = Vec::new();
    let mut type_to_assembly: BTreeMap<usize, String> = BTreeMap::new();
    let img_count = images_size / img_stride;
    for i in 0..img_count {
        let off = images_off + i * img_stride;
        let name_idx = read_i32_le(&data, off).unwrap_or(-1);
        let type_start = read_i32_le(&data, off + 8).unwrap_or(-1);
        let type_count = read_i32_le(&data, off + 12).unwrap_or(0);
        let asm_name = read_cstr(&data, str_off, name_idx);
        assemblies.push(Json::Object(vec![
            ("index".into(), Json::Uint(i as u64)),
            ("name".into(), Json::Str(asm_name.clone())),
            ("type_start".into(), Json::Int(type_start as i64)),
            ("type_count".into(), Json::Int(type_count as i64)),
        ]));
        if type_start >= 0 && type_count > 0 {
            let start = type_start as usize;
            let count = type_count as usize;
            for t in start..start.saturating_add(count) {
                type_to_assembly.insert(t, asm_name.clone());
            }
        }
    }

    let field_count = fields_size / field_stride;
    let mut all_fields = Vec::with_capacity(field_count);
    for i in 0..field_count {
        let off = fields_off + i * field_stride;
        let name_idx = read_i32_le(&data, off).unwrap_or(-1);
        let type_idx = read_i32_le(&data, off + 4).unwrap_or(0);
        all_fields.push((read_cstr(&data, str_off, name_idx), type_idx));
    }

    struct RawMethod {
        name: String,
        argc: u16,
        is_static: bool,
    }
    let method_count = methods_size / method_stride;
    let mut methods_by_type: BTreeMap<i32, Vec<RawMethod>> = BTreeMap::new();
    for i in 0..method_count {
        let off = methods_off + i * method_stride;
        let name_idx = read_i32_le(&data, off).unwrap_or(-1);
        let decl_type = read_i32_le(&data, off + 4).unwrap_or(-1);
        let (flags, argc) = match method_stride {
            36 => (
                read_u16_le(&data, off + 28).unwrap_or(0),
                read_u16_le(&data, off + 34).unwrap_or(0),
            ),
            32 => (
                read_u16_le(&data, off + 24).unwrap_or(0),
                read_u16_le(&data, off + 30).unwrap_or(0),
            ),
            _ => (
                read_u16_le(&data, off + 48).unwrap_or(0),
                read_u16_le(&data, off + 54).unwrap_or(0),
            ),
        };
        methods_by_type
            .entry(decl_type)
            .or_default()
            .push(RawMethod {
                name: read_cstr(&data, str_off, name_idx),
                argc,
                is_static: (flags & 0x0010) != 0,
            });
    }

    let type_count_total = types_size / type_stride;
    let mut classes = Vec::with_capacity(type_count_total);
    let mut methods_out = Vec::new();
    let mut fields_out = Vec::new();

    for t_idx in 0..type_count_total {
        let off = types_off + t_idx * type_stride;
        let name_idx = read_i32_le(&data, off).unwrap_or(-1);
        let ns_idx = read_i32_le(&data, off + 4).unwrap_or(-1);
        let cname = read_cstr(&data, str_off, name_idx);
        let cns = read_cstr(&data, str_off, ns_idx);
        let asm = type_to_assembly.get(&t_idx).cloned().unwrap_or_default();
        let cls_methods = methods_by_type
            .get(&(t_idx as i32))
            .map(Vec::as_slice)
            .unwrap_or(&[]);

        let mut cls_field_count = 0usize;
        // Standard v27..v31 Il2CppTypeDefinition (88 bytes):
        // fieldStart is at +32 (int32), field_count is at +68 (uint16).
        if type_stride == 88 && version >= 27 {
            let f_start = read_i32_le(&data, off + 32).unwrap_or(-1);
            let f_cnt = read_u16_le(&data, off + 68).unwrap_or(0) as usize;
            if f_start >= 0 {
                let start = f_start as usize;
                if start.saturating_add(f_cnt) <= field_count {
                    cls_field_count = f_cnt;
                    for (fname, ftype) in &all_fields[start..start + f_cnt] {
                        fields_out.push(Json::Object(vec![
                            ("assembly".into(), Json::Str(asm.clone())),
                            ("namespace".into(), Json::Str(cns.clone())),
                            ("class".into(), Json::Str(cname.clone())),
                            ("name".into(), Json::Str(fname.clone())),
                            ("type_index".into(), Json::Int(*ftype as i64)),
                        ]));
                    }
                }
            }
        }

        classes.push(Json::Object(vec![
            ("index".into(), Json::Uint(t_idx as u64)),
            ("assembly".into(), Json::Str(asm.clone())),
            ("namespace".into(), Json::Str(cns.clone())),
            ("name".into(), Json::Str(cname.clone())),
            ("method_count".into(), Json::Uint(cls_methods.len() as u64)),
            ("field_count".into(), Json::Uint(cls_field_count as u64)),
        ]));

        for m in cls_methods {
            methods_out.push(Json::Object(vec![
                ("assembly".into(), Json::Str(asm.clone())),
                ("namespace".into(), Json::Str(cns.clone())),
                ("class".into(), Json::Str(cname.clone())),
                ("name".into(), Json::Str(m.name.clone())),
                ("argc".into(), Json::Uint(m.argc as u64)),
                ("static".into(), Json::Bool(m.is_static)),
            ]));
        }
    }

    Ok(MetadataReport {
        status: "ok".to_owned(),
        version: Some(version),
        sha256: Some(sha),
        assemblies,
        classes,
        methods: methods_out,
        fields: fields_out,
    })
}

/// Scan the first 4096 bytes of Unity data headers for `<20XX|6000>.<minor>.<patch><tag><rev>`.
pub fn detect_unity_version(root: &Path) -> Option<String> {
    let candidates = [
        "assets/bin/Data/globalgamemanagers",
        "assets/bin/Data/data.unity3d",
        "globalgamemanagers",
        "data.unity3d",
    ];
    for rel in candidates {
        let p = root.join(rel);
        let Ok(mut f) = fs::File::open(&p) else {
            continue;
        };
        let mut buf = [0u8; 4096];
        let Ok(n) = f.read(&mut buf) else {
            continue;
        };
        if let Some(ver) = find_unity_version_in_bytes(&buf[..n]) {
            return Some(ver);
        }
    }
    None
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn find_unity_version_in_bytes(buf: &[u8]) -> Option<String> {
    for i in 0..buf.len() {
        if i > 0 && is_word_byte(buf[i - 1]) {
            continue;
        }
        let rest = &buf[i..];
        let prefix_ok = if rest.len() >= 5 && rest[0] == b'2' && rest[1] == b'0' {
            rest[2].is_ascii_digit() && rest[3].is_ascii_digit() && rest[4] == b'.'
        } else {
            rest.starts_with(b"6000.")
        };
        if !prefix_ok {
            continue;
        }
        let mut p = 5usize;
        let minor_start = p;
        while p < rest.len() && rest[p].is_ascii_digit() {
            p += 1;
        }
        if p == minor_start || p >= rest.len() || rest[p] != b'.' {
            continue;
        }
        p += 1;
        let patch_start = p;
        while p < rest.len() && rest[p].is_ascii_digit() {
            p += 1;
        }
        if p == patch_start || p >= rest.len() || !rest[p].is_ascii_lowercase() {
            continue;
        }
        p += 1;
        let rev_start = p;
        while p < rest.len() && rest[p].is_ascii_digit() {
            p += 1;
        }
        if p == rev_start {
            continue;
        }
        if p < rest.len() && is_word_byte(rest[p]) {
            continue;
        }
        return std::str::from_utf8(&rest[..p]).ok().map(str::to_owned);
    }
    None
}

fn walk_files(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("read_dir {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("dir entry {}: {e}", dir.display()))?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| format!("stat {}: {e}", path.display()))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            walk_files(root, &path, out)?;
        } else if meta.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn is_same_or_inside(src: &Path, out: &Path) -> bool {
    let Ok(src_canon) = fs::canonicalize(src) else {
        return false;
    };
    if let Ok(out_canon) = fs::canonicalize(out) {
        return out_canon == src_canon || out_canon.starts_with(&src_canon);
    }
    // Walk up until an existing ancestor is found, then append remaining components.
    let mut suffix = Vec::new();
    let mut cur = out;
    while !cur.exists() {
        if let Some(name) = cur.file_name() {
            suffix.push(name.to_os_string());
        } else {
            break;
        }
        match cur.parent() {
            Some(p) if !p.as_os_str().is_empty() => cur = p,
            _ => break,
        }
    }
    if let Ok(mut base) = fs::canonicalize(cur) {
        for comp in suffix.into_iter().rev() {
            base.push(comp);
        }
        return base == src_canon || base.starts_with(&src_canon);
    }
    false
}

pub fn inspect_gamedata(gamedata: &Path, output_dir: &Path) -> Result<Json, String> {
    if !gamedata.is_dir() {
        return Err(format!("gamedata directory not found: {}", gamedata.display()));
    }
    if is_same_or_inside(gamedata, output_dir) {
        return Err("--output must be outside the input gamedata directory".to_owned());
    }
    fs::create_dir_all(output_dir)
        .map_err(|e| format!("mkdir {}: {e}", output_dir.display()))?;

    let mut all_files = Vec::new();
    walk_files(gamedata, gamedata, &mut all_files)?;
    all_files.sort();

    let mut so_rel = Vec::new();
    let mut so_basenames = BTreeSet::new();
    let mut dll_count = 0usize;
    let mut meta_candidates = Vec::new();

    for path in &all_files {
        let rel = path
            .strip_prefix(gamedata)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        if rel.ends_with(".so") {
            if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                so_basenames.insert(name.to_owned());
            }
            so_rel.push(rel);
        } else if rel.ends_with(".dll") {
            dll_count += 1;
        } else if path
            .file_name()
            .and_then(|s| s.to_str())
            == Some("global-metadata.dat")
        {
            meta_candidates.push(path.clone());
        }
    }

    let unity_version = detect_unity_version(gamedata);
    let backend = if so_basenames.contains("libil2cpp.so") || !meta_candidates.is_empty() {
        "il2cpp"
    } else if dll_count > 0 {
        "mono"
    } else {
        "unknown"
    };

    let meta_report = if let Some(first) = meta_candidates.first() {
        parse_il2cpp_metadata(first)?
    } else {
        MetadataReport {
            status: "absent".to_owned(),
            version: None,
            sha256: None,
            assemblies: Vec::new(),
            classes: Vec::new(),
            methods: Vec::new(),
            fields: Vec::new(),
        }
    };

    let detected_sdks = detect_sdks_from_libs(&so_basenames);
    let mut recommended_caps: Vec<String> = [
        "platform_log_stderr",
        "android_base",
        "android_jni_vm",
        "reply_catalog",
        "android_elf_load",
        "android_bionic",
        "android_native_events",
        "android_media_fallback",
        "android_zlib",
        "android_assets",
        "platform_sdl_runtime",
        "il2cpp_patch",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let mut notes = Vec::new();
    for sdk in &detected_sdks {
        match sdk.as_str() {
            "fmod" => recommended_caps.push("sdk_fmod".to_owned()),
            "xlua" => recommended_caps.push("sdk_xlua".to_owned()),
            "unity_burst" => recommended_caps.push("sdk_unity_burst".to_owned()),
            "anogs_anti_cheat_shell" => notes.push(
                "Detected native anti-cheat shell (libanogs/libanort): bootstrap requires L3 native Android/JNI adapter, not Lua scripting.".to_owned(),
            ),
            _ => {}
        }
    }
    if let Some(ref ver) = unity_version {
        if ver.starts_with("6000.") {
            recommended_caps.push("unity_6".to_owned());
        } else if ver.starts_with("2022.") {
            recommended_caps.push("unity_2022_3".to_owned());
        } else if ver.starts_with("2021.") || ver.starts_with("2020.") {
            recommended_caps.push("unity_2021_3".to_owned());
        }
    }

    let engine = if backend != "unknown" || unity_version.is_some() {
        "unity"
    } else {
        "unknown"
    };

    let game_json = Json::Object(vec![
        ("source_dir".into(), Json::Str(gamedata.display().to_string())),
        ("engine".into(), Json::Str(engine.to_owned())),
        (
            "unity_version".into(),
            unity_version
                .clone()
                .map(Json::Str)
                .unwrap_or(Json::Null),
        ),
        ("scripting_backend".into(), Json::Str(backend.to_owned())),
        (
            "native_libraries".into(),
            Json::Array(so_rel.into_iter().map(Json::Str).collect()),
        ),
        ("managed_dll_count".into(), Json::Uint(dll_count as u64)),
        ("metadata_status".into(), Json::Str(meta_report.status.clone())),
        (
            "metadata_version".into(),
            meta_report
                .version
                .map(|v| Json::Uint(v as u64))
                .unwrap_or(Json::Null),
        ),
        (
            "metadata_sha256".into(),
            meta_report.sha256.map(Json::Str).unwrap_or(Json::Null),
        ),
    ]);

    let capabilities_json = Json::Object(vec![
        (
            "detected_sdks".into(),
            Json::Array(detected_sdks.iter().cloned().map(Json::Str).collect()),
        ),
        (
            "recommended_runtime_capabilities".into(),
            Json::Array(recommended_caps.into_iter().map(Json::Str).collect()),
        ),
        (
            "optional_dev_capabilities".into(),
            Json::Array(vec![Json::Str("plugin_lua".to_owned())]),
        ),
        (
            "notes".into(),
            Json::Array(notes.into_iter().map(Json::Str).collect()),
        ),
    ]);

    let asm_count = meta_report.assemblies.len();
    let cls_count = meta_report.classes.len();
    let meth_count = meta_report.methods.len();
    let field_count = meta_report.fields.len();

    let write_file = |name: &str, val: Json| -> Result<(), String> {
        let p = output_dir.join(name);
        fs::write(&p, val.to_pretty_string()).map_err(|e| format!("write {}: {e}", p.display()))
    };
    write_file("game.json", game_json)?;
    write_file("capabilities.json", capabilities_json)?;
    write_file("assemblies.json", Json::Array(meta_report.assemblies))?;
    write_file("classes.json", Json::Array(meta_report.classes))?;
    write_file("methods.json", Json::Array(meta_report.methods))?;
    write_file("fields.json", Json::Array(meta_report.fields))?;

    Ok(Json::Object(vec![
        ("output".into(), Json::Str(output_dir.display().to_string())),
        ("engine".into(), Json::Str(engine.to_owned())),
        (
            "unity_version".into(),
            unity_version.map(Json::Str).unwrap_or(Json::Null),
        ),
        ("scripting_backend".into(), Json::Str(backend.to_owned())),
        ("metadata_status".into(), Json::Str(meta_report.status)),
        ("assemblies".into(), Json::Uint(asm_count as u64)),
        ("classes".into(), Json::Uint(cls_count as u64)),
        ("methods".into(), Json::Uint(meth_count as u64)),
        ("fields".into(), Json::Uint(field_count as u64)),
        (
            "detected_sdks".into(),
            Json::Array(detected_sdks.into_iter().map(Json::Str).collect()),
        ),
    ]))
}
