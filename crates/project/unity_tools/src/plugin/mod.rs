//! INPUT:  TOML (`[[il2cpp_patch]]`) or Lua (`unity.rule { ... }`) plugin files and optional `analysis/` directory
//! OUTPUT:  structured JSON diagnostic report (`ok`, `files[]`, `errors[]`, `warnings[]`)
//! POS:    static offline validator for Rudroid L1/L2 rapid-adaptation plugins without requiring Python or Docker
#![forbid(unsafe_code)]

use crate::json::Json;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const VALID_MODES: &[&str] = &[
    "bypass",
    "force_return",
    "freeze",
    "scale",
    "set_hfa",
    "string_fallback",
    "temp_override",
    "trace",
];

const FORBIDDEN_LUA_TOKENS: &[&str] = &[
    "io.",
    "os.",
    "debug.",
    "dofile(",
    "loadfile(",
    "load(",
];

#[derive(Debug, Default)]
struct Rule {
    assembly: String,
    namespace: String,
    class: String,
    method: String,
    mode: Option<String>,
    argc: i64,
    arg: i64,
    field_name: Option<String>,
    field_offset: Option<i64>,
    match_string: Option<String>,
    fallback_string: Option<String>,
    has_expected: bool,
    restore_after_call: bool,
    hfa: Option<Vec<f64>>,
}

impl Rule {
    fn new_default(default_arg: i64) -> Self {
        Self {
            assembly: "Assembly-CSharp".to_owned(),
            namespace: String::new(),
            class: String::new(),
            method: String::new(),
            mode: None,
            argc: 0,
            arg: default_arg,
            field_name: None,
            field_offset: None,
            match_string: None,
            fallback_string: None,
            has_expected: false,
            restore_after_call: false,
            hfa: None,
        }
    }

    fn resolved_mode(&self, default_mode: &str) -> String {
        if let Some(ref m) = self.mode {
            return m.clone();
        }
        if self.hfa.as_ref().map(|v| !v.is_empty()).unwrap_or(false) {
            "set_hfa".to_owned()
        } else if self.match_string.is_some() && self.fallback_string.is_some() {
            "string_fallback".to_owned()
        } else if self.field_name.is_some() || self.field_offset.is_some() {
            if self.restore_after_call || self.has_expected {
                "temp_override".to_owned()
            } else {
                "freeze".to_owned()
            }
        } else {
            default_mode.to_owned()
        }
    }
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_str = false;
    let mut escaped = false;
    for (idx, b) in line.bytes().enumerate() {
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
        } else if b == b'"' {
            in_str = true;
        } else if b == b'#' {
            return &line[..idx];
        }
    }
    line
}

fn parse_quoted_str(s: &str) -> Option<String> {
    let t = s.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        Some(t[1..t.len() - 1].replace("\\\"", "\"").replace("\\\\", "\\"))
    } else if t.len() >= 2 && t.starts_with('\'') && t.ends_with('\'') {
        Some(t[1..t.len() - 1].to_owned())
    } else {
        None
    }
}

fn parse_float_list(s: &str, open: char, close: char) -> Option<Vec<f64>> {
    let t = s.trim();
    if !t.starts_with(open) || !t.ends_with(close) {
        return None;
    }
    let inner = t[1..t.len() - 1].trim();
    if inner.is_empty() {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for part in inner.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        let v: f64 = p.parse().ok()?;
        out.push(v);
    }
    Some(out)
}

fn apply_kv(rule: &mut Rule, key: &str, raw_val: &str, list_open: char, list_close: char) -> Result<(), String> {
    let val = raw_val.trim();
    match key {
        "assembly" => {
            if let Some(s) = parse_quoted_str(val) {
                rule.assembly = s;
            }
        }
        "namespace" => {
            if let Some(s) = parse_quoted_str(val) {
                rule.namespace = s;
            }
        }
        "class" => {
            if let Some(s) = parse_quoted_str(val) {
                rule.class = s;
            }
        }
        "method" => {
            if let Some(s) = parse_quoted_str(val) {
                rule.method = s;
            }
        }
        "mode" => {
            if let Some(s) = parse_quoted_str(val) {
                rule.mode = Some(s);
            }
        }
        "argc" => {
            rule.argc = val
                .parse::<i64>()
                .map_err(|_| format!("invalid integer for `argc`: {val}"))?;
        }
        "arg" => {
            rule.arg = val
                .parse::<i64>()
                .map_err(|_| format!("invalid integer for `arg`: {val}"))?;
        }
        "field_name" => {
            if let Some(s) = parse_quoted_str(val) {
                rule.field_name = Some(s);
            }
        }
        "field" => {
            if let Some(s) = parse_quoted_str(val) {
                if rule.field_name.is_none() {
                    rule.field_name = Some(s);
                }
            } else if let Ok(n) = val.parse::<i64>() {
                rule.field_offset = Some(n);
            } else if let Some(hex_s) = val.strip_prefix("0x").or_else(|| val.strip_prefix("0X")) {
                let n = i64::from_str_radix(hex_s, 16)
                    .map_err(|_| format!("invalid hex field offset: {val}"))?;
                rule.field_offset = Some(n);
            }
        }
        "field_offset" => {
            if let Ok(n) = val.parse::<i64>() {
                rule.field_offset = Some(n);
            } else if let Some(hex_s) = val.strip_prefix("0x").or_else(|| val.strip_prefix("0X")) {
                let n = i64::from_str_radix(hex_s, 16)
                    .map_err(|_| format!("invalid hex field_offset: {val}"))?;
                rule.field_offset = Some(n);
            } else {
                return Err(format!("invalid integer for `field_offset`: {val}"));
            }
        }
        "match_string" => {
            if let Some(s) = parse_quoted_str(val) {
                rule.match_string = Some(s);
            }
        }
        "fallback_string" => {
            if let Some(s) = parse_quoted_str(val) {
                rule.fallback_string = Some(s);
            }
        }
        "expected" => {
            rule.has_expected = true;
        }
        "restore_after_call" => {
            rule.restore_after_call = val == "true";
        }
        "hfa" | "hfa_values" => {
            if let Some(v) = parse_float_list(val, list_open, list_close) {
                rule.hfa = Some(v);
            } else {
                return Err(format!("invalid float list for `{key}`: {val}"));
            }
        }
        _ => {}
    }
    Ok(())
}

fn parse_toml_rules(text: &str) -> Result<Vec<Rule>, Vec<String>> {
    let mut rules = Vec::new();
    let mut errors = Vec::new();
    let mut in_patch = false;
    let mut current: Option<Rule> = None;

    for (line_no, raw_line) in text.lines().enumerate() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("[[") && line.ends_with("]]") {
            if let Some(r) = current.take() {
                rules.push(r);
            }
            let header = line[2..line.len() - 2].trim();
            if header == "il2cpp_patch" {
                in_patch = true;
                current = Some(Rule::new_default(0));
            } else {
                in_patch = false;
            }
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            if let Some(r) = current.take() {
                rules.push(r);
            }
            in_patch = false;
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if in_patch {
                if let Some(ref mut r) = current {
                    if let Err(e) = apply_kv(r, k.trim(), v.trim(), '[', ']') {
                        errors.push(format!("line {}: {e}", line_no + 1));
                    }
                }
            }
        } else {
            errors.push(format!("TOML syntax error at line {}: `{line}`", line_no + 1));
        }
    }
    if let Some(r) = current {
        rules.push(r);
    }
    if errors.is_empty() {
        Ok(rules)
    } else {
        Err(errors)
    }
}

fn strip_lua_comments_and_strings(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let bytes = line.as_bytes();
        let mut i = 0;
        let mut in_str = false;
        let mut quote = b'"';
        let mut escaped = false;
        while i < bytes.len() {
            let b = bytes[i];
            if in_str {
                if escaped {
                    escaped = false;
                } else if b == b'\\' {
                    escaped = true;
                } else if b == quote {
                    in_str = false;
                }
                out.push(' ');
            } else if b == b'"' || b == b'\'' {
                in_str = true;
                quote = b;
                out.push(' ');
            } else if b == b'-' && i + 1 < bytes.len() && bytes[i + 1] == b'-' {
                break;
            } else {
                // Safe: only ASCII delimiters are inspected; push UTF-8 char intact.
                let ch = line[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
                continue;
            }
            i += 1;
        }
        out.push('\n');
    }
    out
}

fn contains_lua_global_token(code: &str, token: &str) -> bool {
    let bytes = code.as_bytes();
    let mut offset = 0;
    while let Some(rel) = code[offset..].find(token) {
        let idx = offset + rel;
        let boundary_ok = idx == 0
            || !matches!(
                bytes[idx - 1],
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'.' | b':'
            );
        if boundary_ok {
            return true;
        }
        offset = idx + 1;
    }
    false
}

fn strip_lua_line_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let mut in_str = false;
        let mut quote = b'"';
        let mut escaped = false;
        let bytes = line.as_bytes();
        let mut cut = bytes.len();
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if in_str {
                if escaped {
                    escaped = false;
                } else if b == b'\\' {
                    escaped = true;
                } else if b == quote {
                    in_str = false;
                }
            } else if b == b'"' || b == b'\'' {
                in_str = true;
                quote = b;
            } else if b == b'-' && i + 1 < bytes.len() && bytes[i + 1] == b'-' {
                cut = i;
                break;
            }
            i += 1;
        }
        out.push_str(&line[..cut]);
        out.push('\n');
    }
    out
}

fn extract_lua_rules(text: &str) -> (Vec<Rule>, Vec<String>) {
    let cleaned = strip_lua_line_comments(text);
    let bytes = cleaned.as_bytes();
    let mut rules = Vec::new();
    let mut errors = Vec::new();
    let mut pos = 0usize;

    while let Some(rel) = cleaned[pos..].find("unity.rule") {
        let mut cursor = pos + rel + "unity.rule".len();
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if cursor >= bytes.len() || bytes[cursor] != b'{' {
            pos = cursor;
            continue;
        }
        let body_start = cursor + 1;
        let mut depth = 1usize;
        cursor = body_start;
        let mut in_str = false;
        let mut quote = b'"';
        let mut escaped = false;
        while cursor < bytes.len() && depth > 0 {
            let b = bytes[cursor];
            if in_str {
                if escaped {
                    escaped = false;
                } else if b == b'\\' {
                    escaped = true;
                } else if b == quote {
                    in_str = false;
                }
            } else if b == b'"' || b == b'\'' {
                in_str = true;
                quote = b;
            } else if b == b'{' {
                depth += 1;
            } else if b == b'}' {
                depth -= 1;
            }
            cursor += 1;
        }
        if depth != 0 {
            errors.push("unterminated `unity.rule { ... }` block".to_owned());
            break;
        }
        let body = &cleaned[body_start..cursor - 1];
        let mut rule = Rule::new_default(-1);
        for entry in split_top_level(body) {
            if let Some((k, v)) = entry.split_once('=') {
                if let Err(e) = apply_kv(&mut rule, k.trim(), v.trim(), '{', '}') {
                    errors.push(e);
                }
            }
        }
        rules.push(rule);
        pos = cursor;
    }
    (rules, errors)
}

fn split_top_level(body: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let bytes = body.as_bytes();
    let mut start = 0usize;
    let mut depth = 0usize;
    let mut in_str = false;
    let mut quote = b'"';
    let mut escaped = false;
    for (i, &b) in bytes.iter().enumerate() {
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == quote {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' | b'\'' => {
                in_str = true;
                quote = b;
            }
            b'{' | b'[' | b'(' => depth += 1,
            b'}' | b']' | b')' => depth = depth.saturating_sub(1),
            b',' | b';' | b'\n' if depth == 0 => {
                let slice = body[start..i].trim();
                if !slice.is_empty() {
                    parts.push(slice);
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    let tail = body[start..].trim();
    if !tail.is_empty() {
        parts.push(tail);
    }
    parts
}

struct AnalysisIndex {
    classes: BTreeSet<(String, String, String)>,
    methods: BTreeMap<(String, String, String, String, i64), usize>,
    fields: Option<BTreeSet<(String, String, String, String)>>,
}

fn strip_dll(asm: &str) -> String {
    asm.strip_suffix(".dll").unwrap_or(asm).to_owned()
}

fn load_analysis(dir: &Path) -> Result<Option<AnalysisIndex>, String> {
    let c_path = dir.join("classes.json");
    let m_path = dir.join("methods.json");
    if !c_path.is_file() || !m_path.is_file() {
        return Ok(None);
    }
    let c_json = Json::parse(
        &fs::read_to_string(&c_path).map_err(|e| format!("read {}: {e}", c_path.display()))?,
    )?;
    let m_json = Json::parse(
        &fs::read_to_string(&m_path).map_err(|e| format!("read {}: {e}", m_path.display()))?,
    )?;
    let mut classes = BTreeSet::new();
    for item in c_json.as_array().unwrap_or(&[]) {
        let asm = strip_dll(item.get("assembly").and_then(Json::as_str).unwrap_or(""));
        let ns = item.get("namespace").and_then(Json::as_str).unwrap_or("").to_owned();
        let name = item.get("name").and_then(Json::as_str).unwrap_or("").to_owned();
        classes.insert((asm, ns, name));
    }
    let mut methods = BTreeMap::new();
    for item in m_json.as_array().unwrap_or(&[]) {
        let asm = strip_dll(item.get("assembly").and_then(Json::as_str).unwrap_or(""));
        let ns = item.get("namespace").and_then(Json::as_str).unwrap_or("").to_owned();
        let cls = item.get("class").and_then(Json::as_str).unwrap_or("").to_owned();
        let name = item.get("name").and_then(Json::as_str).unwrap_or("").to_owned();
        let argc = item.get("argc").and_then(Json::as_i64).unwrap_or(0);
        *methods.entry((asm, ns, cls, name, argc)).or_insert(0) += 1;
    }

    let f_path = dir.join("fields.json");
    let fields = if f_path.is_file() {
        let f_json = Json::parse(
            &fs::read_to_string(&f_path).map_err(|e| format!("read {}: {e}", f_path.display()))?,
        )?;
        let arr = f_json.as_array().unwrap_or(&[]);
        if arr.is_empty() {
            None
        } else {
            let mut set = BTreeSet::new();
            for item in arr {
                let asm = strip_dll(item.get("assembly").and_then(Json::as_str).unwrap_or(""));
                let ns = item.get("namespace").and_then(Json::as_str).unwrap_or("").to_owned();
                let cls = item.get("class").and_then(Json::as_str).unwrap_or("").to_owned();
                let name = item.get("name").and_then(Json::as_str).unwrap_or("").to_owned();
                set.insert((asm, ns, cls, name));
            }
            Some(set)
        }
    } else {
        None
    };

    Ok(Some(AnalysisIndex {
        classes,
        methods,
        fields,
    }))
}

fn validate_rules(
    rules: &[Rule],
    default_mode: &str,
    analysis: Option<&AnalysisIndex>,
) -> (Vec<String>, Vec<String>) {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    for (idx, r) in rules.iter().enumerate() {
        let prefix = format!("rule[{idx}]");
        if r.class.is_empty() || r.method.is_empty() {
            errors.push(format!("{prefix}: missing required `class` or `method`"));
            continue;
        }
        let mode = r.resolved_mode(default_mode);
        if !VALID_MODES.contains(&mode.as_str()) {
            errors.push(format!("{prefix}: unsupported mode `{mode}`"));
        }
        if !(0..=6).contains(&r.argc) {
            errors.push(format!("{prefix}: `argc` must be integer in 0..=6 (got {})", r.argc));
        }
        if !(-1..=6).contains(&r.arg) {
            errors.push(format!("{prefix}: `arg` must be integer in -1..=6 (got {})", r.arg));
        }
        if matches!(mode.as_str(), "scale" | "freeze" | "temp_override")
            && r.field_name.is_none()
            && !r.field_offset.map(|v| v >= 0).unwrap_or(false)
        {
            errors.push(format!(
                "{prefix}: mode `{mode}` requires `field_name` or non-negative `field` offset"
            ));
        }
        if mode == "string_fallback"
            && (r.match_string.as_deref().unwrap_or("").is_empty()
                || r.fallback_string.as_deref().unwrap_or("").is_empty())
        {
            errors.push(format!(
                "{prefix}: mode `string_fallback` requires `match_string` and `fallback_string`"
            ));
        }
        if mode == "set_hfa" {
            let count = r.hfa.as_ref().map(Vec::len).unwrap_or(0);
            if !(1..=4).contains(&count) {
                errors.push(format!(
                    "{prefix}: mode `set_hfa` requires `hfa` with 1..=4 floats (got {count})"
                ));
            }
        }

        if let Some(idx_data) = analysis {
            let asm = strip_dll(&r.assembly);
            let cls_key = (asm.clone(), r.namespace.clone(), r.class.clone());
            if !idx_data.classes.contains(&cls_key) {
                errors.push(format!(
                    "{prefix}: class `{}.{}` not found in assembly `{asm}`",
                    r.namespace, r.class
                ));
            } else {
                let m_key = (
                    asm.clone(),
                    r.namespace.clone(),
                    r.class.clone(),
                    r.method.clone(),
                    r.argc,
                );
                match idx_data.methods.get(&m_key).copied().unwrap_or(0) {
                    0 => errors.push(format!(
                        "{prefix}: method `{}.{}(argc={})` not found in `{asm}`",
                        r.class, r.method, r.argc
                    )),
                    n if n > 1 => warnings.push(format!(
                        "{prefix}: method `{}.{}(argc={})` has {n} overloads (unique_method may reject)",
                        r.class, r.method, r.argc
                    )),
                    _ => {}
                }
            }
            if let (Some(ref fname), Some(ref fields_set)) = (&r.field_name, &idx_data.fields) {
                let f_key = (asm.clone(), r.namespace.clone(), r.class.clone(), fname.clone());
                if !fields_set.contains(&f_key) {
                    errors.push(format!(
                        "{prefix}: field `{fname}` not found on `{}.{}` in `{asm}`",
                        r.namespace, r.class
                    ));
                }
            }
        }
    }
    (errors, warnings)
}

fn collect_plugin_files(target: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if target.is_file() {
        out.push(target.to_path_buf());
        return Ok(());
    }
    let entries = fs::read_dir(target).map_err(|e| format!("read_dir {}: {e}", target.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("dir entry {}: {e}", target.display()))?;
        let p = entry.path();
        let meta = fs::symlink_metadata(&p).map_err(|e| format!("stat {}: {e}", p.display()))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_plugin_files(&p, out)?;
        } else if meta.is_file() {
            out.push(p);
        }
    }
    Ok(())
}

pub fn check_plugins(target: &Path, analysis_dir: Option<&Path>) -> Result<(bool, Json), String> {
    if !target.exists() {
        return Err(format!("target path not found: {}", target.display()));
    }
    let analysis = match analysis_dir {
        Some(dir) => load_analysis(dir)?,
        None => None,
    };

    let mut files = Vec::new();
    collect_plugin_files(target, &mut files)?;
    files.sort();

    let mut checked = Vec::new();
    let mut total_errors = 0usize;

    for path in files {
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        if ext != "toml" && ext != "lua" {
            continue;
        }
        let text = fs::read_to_string(&path)
            .map_err(|e| format!("read {}: {e}", path.display()))?;
        let mut errors = Vec::new();
        let mut rules = Vec::new();
        let default_mode;
        if ext == "toml" {
            default_mode = "scale";
            match parse_toml_rules(&text) {
                Ok(parsed) => rules = parsed,
                Err(errs) => errors.extend(errs),
            }
        } else {
            default_mode = "trace";
            let code_only = strip_lua_comments_and_strings(&text);
            for bad in FORBIDDEN_LUA_TOKENS {
                if contains_lua_global_token(&code_only, bad) {
                    errors.push(format!("sandbox violation: forbidden Lua call `{bad}`"));
                }
            }
            let (parsed, parse_errs) = extract_lua_rules(&text);
            rules = parsed;
            errors.extend(parse_errs);
        }

        let (r_err, r_warn) = validate_rules(&rules, default_mode, analysis.as_ref());
        errors.extend(r_err);
        total_errors += errors.len();

        checked.push(Json::Object(vec![
            ("file".into(), Json::Str(path.display().to_string())),
            ("kind".into(), Json::Str(ext.to_owned())),
            ("rule_count".into(), Json::Uint(rules.len() as u64)),
            ("ok".into(), Json::Bool(errors.is_empty())),
            (
                "errors".into(),
                Json::Array(errors.into_iter().map(Json::Str).collect()),
            ),
            (
                "warnings".into(),
                Json::Array(r_warn.into_iter().map(Json::Str).collect()),
            ),
        ]));
    }

    let ok = total_errors == 0;
    let report = Json::Object(vec![
        ("ok".into(), Json::Bool(ok)),
        ("files".into(), Json::Array(checked)),
    ]);
    Ok((ok, report))
}
