//! INPUT:  synthetic ZIP/APK/XAPK fixtures, corrupt/conflicting archives, multi-chunk DEFLATE streams, IL2CPP v29 metadata & plugins
//! OUTPUT:  regression proof for P0 integrity/atomicity/conflict fixes, P1 streaming memory cap, and Stage 1 end-to-end behavior
//! POS:    integration test suite runnable via `bash crates/scripts/docker-rust.sh unity-tools`
#![forbid(unsafe_code)]

use rudroid_unity_tools::apk::{
    extract_container, extract_container_with_options, inspect_container,
    inspect_container_with_options, publish_into_existing_dir_with_mover, ExtractOptions,
    InspectOptions, PadLayout,
};
use rudroid_unity_tools::archive::crc32::{crc32_bytes, Crc32Writer};
use rudroid_unity_tools::archive::deflate::{inflate_raw_stream, STREAM_CHUNK_BYTES};
use rudroid_unity_tools::archive::zip::{
    parse_byte_size, validate_member_path, ExtractLimits, ZipArchive, MAX_ENTRIES_DEFAULT,
};
use rudroid_unity_tools::json::Json;
use rudroid_unity_tools::metadata::inspect_gamedata;
use rudroid_unity_tools::plugin::check_plugins;
use rudroid_unity_tools::sha256::sha256_bytes;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

fn test_temp_dir(label: &str) -> PathBuf {
    let n = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "rudroid-unity-tools-it-{}-{}-{n}",
        std::process::id(),
        label
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create test temp dir");
    dir
}

struct ZipSpec<'a> {
    name: &'a str,
    method: u16,
    data: &'a [u8],
    uncompressed_size: u32,
    crc32: u32,
    unix_mode: u16,
}

impl<'a> ZipSpec<'a> {
    fn stored(name: &'a str, payload: &'a [u8], unix_mode: u16) -> Self {
        Self {
            name,
            method: 0,
            data: payload,
            uncompressed_size: payload.len() as u32,
            crc32: crc32_bytes(payload),
            unix_mode,
        }
    }
}

/// Encodes arbitrary payload as valid RFC 1951 multi-block raw DEFLATE (uncompressed DEFLATE blocks,
/// up to 32 KiB per block) so tests exercise real multi-block zlib inflate without external crates.
fn raw_deflate_blocks(payload: &[u8]) -> Vec<u8> {
    const BLOCK_MAX: usize = 32_768;
    let mut out = Vec::with_capacity(payload.len() + (payload.len() / BLOCK_MAX + 1) * 5);
    if payload.is_empty() {
        out.extend_from_slice(&[0x01, 0x00, 0x00, 0xFF, 0xFF]);
        return out;
    }
    let mut off = 0usize;
    while off < payload.len() {
        let end = (off + BLOCK_MAX).min(payload.len());
        let is_final = end == payload.len();
        let chunk = &payload[off..end];
        let len = chunk.len() as u16;
        out.push(if is_final { 0x01 } else { 0x00 });
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(chunk);
        off = end;
    }
    out
}

fn build_zip(entries: &[ZipSpec<'_>]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for e in entries {
        let lfh_off = out.len() as u32;
        let name_b = e.name.as_bytes();
        // Local File Header
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&e.method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&e.crc32.to_le_bytes());
        out.extend_from_slice(&(e.data.len() as u32).to_le_bytes());
        out.extend_from_slice(&e.uncompressed_size.to_le_bytes());
        out.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_b);
        out.extend_from_slice(e.data);

        // Central Directory Entry
        cd.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        cd.extend_from_slice(&((3u16 << 8) | 20u16).to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&e.method.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&e.crc32.to_le_bytes());
        cd.extend_from_slice(&(e.data.len() as u32).to_le_bytes());
        cd.extend_from_slice(&e.uncompressed_size.to_le_bytes());
        cd.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        let ext_attr = (e.unix_mode as u32) << 16;
        cd.extend_from_slice(&ext_attr.to_le_bytes());
        cd.extend_from_slice(&lfh_off.to_le_bytes());
        cd.extend_from_slice(name_b);
    }
    let cd_off = out.len() as u32;
    let cd_size = cd.len() as u32;
    out.extend_from_slice(&cd);
    // EOCD
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn assert_no_staging_leftovers(parent: &Path) {
    for entry in fs::read_dir(parent).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(
            !name.starts_with(".rudroid-"),
            "unexpected leftover staging dir `{name}` in {}",
            parent.display()
        );
    }
}

fn build_synthetic_metadata_v29() -> Vec<u8> {
    let mut strings = Vec::new();
    let mut add_str = |s: &str| -> i32 {
        let off = strings.len() as i32;
        strings.extend_from_slice(s.as_bytes());
        strings.push(0);
        off
    };
    let s_empty = add_str("");
    let s_asm = add_str("Assembly-CSharp.dll");
    let s_cls = add_str("BloomOptimized");
    let s_meth = add_str("OnRenderImage");
    let s_field = add_str("blurIterations");

    let mut image = vec![0u8; 40];
    image[0..4].copy_from_slice(&s_asm.to_le_bytes());
    image[8..12].copy_from_slice(&0i32.to_le_bytes());
    image[12..16].copy_from_slice(&1i32.to_le_bytes());

    let mut field = vec![0u8; 12];
    field[0..4].copy_from_slice(&s_field.to_le_bytes());
    field[4..8].copy_from_slice(&1i32.to_le_bytes());

    let mut method = vec![0u8; 32];
    method[0..4].copy_from_slice(&s_meth.to_le_bytes());
    method[4..8].copy_from_slice(&0i32.to_le_bytes());
    method[24..26].copy_from_slice(&0x0006u16.to_le_bytes());
    method[30..32].copy_from_slice(&2u16.to_le_bytes());

    let mut typedef = vec![0u8; 88];
    typedef[0..4].copy_from_slice(&s_cls.to_le_bytes());
    typedef[4..8].copy_from_slice(&s_empty.to_le_bytes());
    typedef[32..36].copy_from_slice(&0i32.to_le_bytes());
    typedef[68..70].copy_from_slice(&1u16.to_le_bytes());

    let header_len = 256usize;
    let str_off = header_len;
    let methods_off = str_off + strings.len();
    let fields_off = methods_off + method.len();
    let types_off = fields_off + field.len();
    let images_off = types_off + typedef.len();

    let mut blob = vec![0u8; header_len];
    blob[0..4].copy_from_slice(&0xFAB1_1BAFu32.to_le_bytes());
    blob[4..8].copy_from_slice(&29u32.to_le_bytes());
    let mut put_pair = |off: usize, o: usize, s: usize| {
        blob[off..off + 4].copy_from_slice(&(o as i32).to_le_bytes());
        blob[off + 4..off + 8].copy_from_slice(&(s as i32).to_le_bytes());
    };
    put_pair(24, str_off, strings.len());
    put_pair(48, methods_off, method.len());
    put_pair(96, fields_off, field.len());
    put_pair(160, types_off, typedef.len());
    put_pair(168, images_off, image.len());

    blob.extend_from_slice(&strings);
    blob.extend_from_slice(&method);
    blob.extend_from_slice(&field);
    blob.extend_from_slice(&typedef);
    blob.extend_from_slice(&image);
    blob
}

#[test]
fn sha256_and_crc32_known_vectors() {
    assert_eq!(
        sha256_bytes(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(crc32_bytes(b"123456789"), 0xCBF4_3926);
}

#[test]
fn zip_rejects_traversal_symlink_and_duplicates() {
    assert!(validate_member_path("../evil.so").is_err());
    assert!(validate_member_path("/etc/passwd").is_err());
    assert!(validate_member_path("assets\\bad").is_err());
    assert!(validate_member_path("assets/ok/file.dat").is_ok());

    let dir = test_temp_dir("zip-safety");

    let sym_zip = dir.join("sym.zip");
    fs::write(
        &sym_zip,
        build_zip(&[ZipSpec::stored("assets/link", b"/etc/passwd", 0o120777)]),
    )
    .unwrap();
    assert!(ZipArchive::open(&sym_zip, MAX_ENTRIES_DEFAULT).is_err());

    let dup_zip = dir.join("dup.zip");
    fs::write(
        &dup_zip,
        build_zip(&[
            ZipSpec::stored("assets/a.txt", b"1", 0o100644),
            ZipSpec::stored("assets/a.txt", b"2", 0o100644),
        ]),
    )
    .unwrap();
    assert!(ZipArchive::open(&dup_zip, MAX_ENTRIES_DEFAULT).is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn p0_missing_abi_leaves_zero_residue() {
    let dir = test_temp_dir("missing-abi");
    let apk_path = dir.join("v7a_only.apk");
    fs::write(
        &apk_path,
        build_zip(&[
            ZipSpec::stored("assets/data.bin", b"asset-bytes", 0o100644),
            ZipSpec::stored("lib/armeabi-v7a/libil2cpp.so", b"\x7fELF32", 0o100755),
        ]),
    )
    .unwrap();

    // Case 1: output dir does not exist yet -> must not exist after failure.
    let out_missing = dir.join("out_new");
    let err = extract_container(&apk_path, &out_missing, "arm64-v8a", true).unwrap_err();
    assert!(err.contains("arm64-v8a"), "unexpected error: {err}");
    assert!(
        !out_missing.exists(),
        "failed extract left partial output dir behind"
    );
    assert_no_staging_leftovers(&dir);

    // Case 2: pre-existing empty output dir -> must remain completely empty after failure.
    let out_existing = dir.join("out_empty");
    fs::create_dir_all(&out_existing).unwrap();
    assert!(extract_container(&apk_path, &out_existing, "arm64-v8a", false).is_err());
    assert_eq!(
        fs::read_dir(&out_existing).unwrap().count(),
        0,
        "failed extract polluted pre-existing output dir"
    );
    assert_no_staging_leftovers(&dir);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn p0_corrupt_zip_crc_and_stream_fail_with_zero_residue() {
    let dir = test_temp_dir("corrupt-crc");

    // 1. Stored entry with mismatched CRC-32 (corrupt payload bytes)
    let stored_bad_crc = dir.join("stored_bad_crc.apk");
    fs::write(
        &stored_bad_crc,
        build_zip(&[
            ZipSpec::stored("lib/arm64-v8a/libil2cpp.so", b"\x7fELF64", 0o100755),
            ZipSpec {
                name: "assets/level0",
                method: 0,
                data: b"corrupted-payload",
                uncompressed_size: 17,
                crc32: crc32_bytes(b"original--payload"),
                unix_mode: 0o100644,
            },
        ]),
    )
    .unwrap();
    let out1 = dir.join("out1");
    let err1 = extract_container(&stored_bad_crc, &out1, "arm64-v8a", false).unwrap_err();
    assert!(err1.contains("CRC-32 mismatch"), "unexpected err1: {err1}");
    assert!(!out1.exists());
    assert_no_staging_leftovers(&dir);

    // 2. Deflated entry with wrong CRC-32
    let payload = b"deflated-unity-asset-data";
    let deflated = raw_deflate_blocks(payload);
    let deflate_bad_crc = dir.join("deflate_bad_crc.apk");
    fs::write(
        &deflate_bad_crc,
        build_zip(&[
            ZipSpec::stored("lib/arm64-v8a/libil2cpp.so", b"\x7fELF64", 0o100755),
            ZipSpec {
                name: "assets/deflated.bin",
                method: 8,
                data: &deflated,
                uncompressed_size: payload.len() as u32,
                crc32: crc32_bytes(payload) ^ 0xDEAD_BEEF,
                unix_mode: 0o100644,
            },
        ]),
    )
    .unwrap();
    let out2 = dir.join("out2");
    let err2 = extract_container(&deflate_bad_crc, &out2, "arm64-v8a", false).unwrap_err();
    assert!(err2.contains("CRC-32 mismatch"), "unexpected err2: {err2}");
    assert!(!out2.exists());
    assert_no_staging_leftovers(&dir);

    // 3. Truncated DEFLATE bitstream
    let trunc_apk = dir.join("trunc_deflate.apk");
    let truncated = &deflated[..deflated.len() - 3];
    fs::write(
        &trunc_apk,
        build_zip(&[
            ZipSpec::stored("lib/arm64-v8a/libil2cpp.so", b"\x7fELF64", 0o100755),
            ZipSpec {
                name: "assets/trunc.bin",
                method: 8,
                data: truncated,
                uncompressed_size: payload.len() as u32,
                crc32: crc32_bytes(payload),
                unix_mode: 0o100644,
            },
        ]),
    )
    .unwrap();
    let out3 = dir.join("out3");
    let err3 = extract_container(&trunc_apk, &out3, "arm64-v8a", false).unwrap_err();
    assert!(
        err3.contains("truncated") || err3.contains("inflate"),
        "unexpected err3: {err3}"
    );
    assert!(!out3.exists());
    assert_no_staging_leftovers(&dir);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn p0_xapk_cross_split_duplicate_resource_fails_without_overwrite() {
    let dir = test_temp_dir("xapk-conflict");
    let base_apk = build_zip(&[
        ZipSpec::stored("assets/shared.bin", b"from-base", 0o100644),
        ZipSpec::stored("lib/arm64-v8a/libil2cpp.so", b"\x7fELF64", 0o100755),
    ]);
    let split_apk = build_zip(&[ZipSpec::stored(
        "assets/shared.bin",
        b"from-split-override",
        0o100644,
    )]);
    let xapk_path = dir.join("conflict.xapk");
    fs::write(
        &xapk_path,
        build_zip(&[
            ZipSpec::stored("base.apk", &base_apk, 0o100644),
            ZipSpec::stored("split_assets.apk", &split_apk, 0o100644),
        ]),
    )
    .unwrap();

    // inspect must surface the conflict
    let insp = inspect_container(&xapk_path).expect("inspect conflict xapk");
    let conflicts = insp
        .get("conflicts")
        .and_then(Json::as_array)
        .expect("conflicts array");
    assert_eq!(conflicts.len(), 1);
    assert_eq!(
        conflicts[0].get("path").and_then(Json::as_str),
        Some("assets/shared.bin")
    );

    // extract must refuse silent overwrite and leave zero residue
    let out = dir.join("out_conflict");
    let err = extract_container(&xapk_path, &out, "arm64-v8a", true).unwrap_err();
    assert!(
        err.contains("cross-split duplicate resource")
            && err.contains("assets/shared.bin")
            && err.contains("base.apk")
            && err.contains("split_assets.apk"),
        "unexpected conflict error: {err}"
    );
    assert!(!out.exists(), "failed conflict extract left output dir");
    assert_no_staging_leftovers(&dir);

    let _ = fs::remove_dir_all(&dir);
}

struct SpyChunkReader<'a> {
    data: &'a [u8],
    pos: usize,
    read_calls: usize,
    max_buf_seen: usize,
}

impl Read for SpyChunkReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.read_calls += 1;
        self.max_buf_seen = self.max_buf_seen.max(buf.len());
        let rem = self.data.len() - self.pos;
        if rem == 0 {
            return Ok(0);
        }
        let n = rem.min(buf.len());
        buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

#[test]
fn p1_deflate_streams_multi_chunk_member_with_bounded_buffers() {
    // 512 KiB pseudo-random-ish deterministic payload -> >8 chunks of 64 KiB
    let payload: Vec<u8> = (0..(512 * 1024usize))
        .map(|i| ((i.wrapping_mul(31) ^ (i >> 7)) & 0xFF) as u8)
        .collect();
    let expected_crc = crc32_bytes(&payload);
    let compressed = raw_deflate_blocks(&payload);
    assert!(compressed.len() > STREAM_CHUNK_BYTES * 7);

    // 1. Direct spy-reader check: proves `inflate_raw_stream` pulls <= 64 KiB per read across multiple calls.
    let mut spy = SpyChunkReader {
        data: &compressed,
        pos: 0,
        read_calls: 0,
        max_buf_seen: 0,
    };
    let mut sink = io::sink();
    let mut crc_writer = Crc32Writer::new(&mut sink, payload.len() as u64);
    let written =
        inflate_raw_stream(&mut spy, payload.len() as u64, &mut crc_writer).expect("stream inflate");
    assert_eq!(written, payload.len() as u64);
    assert_eq!(crc_writer.finish_crc32(), expected_crc);
    assert!(
        spy.max_buf_seen <= STREAM_CHUNK_BYTES,
        "expected <= {STREAM_CHUNK_BYTES} read buffer, saw {}",
        spy.max_buf_seen
    );
    assert!(
        spy.read_calls >= 8,
        "expected multi-chunk streaming reads, got {}",
        spy.read_calls
    );

    // 2. End-to-end through ZipArchive::extract_to_writer with CRC-32 verification
    let dir = test_temp_dir("stream-zip");
    let zip_path = dir.join("large_deflate.apk");
    fs::write(
        &zip_path,
        build_zip(&[
            ZipSpec::stored("lib/arm64-v8a/libil2cpp.so", b"\x7fELF64", 0o100755),
            ZipSpec {
                name: "assets/big_bundle.bin",
                method: 8,
                data: &compressed,
                uncompressed_size: payload.len() as u32,
                crc32: expected_crc,
                unix_mode: 0o100644,
            },
        ]),
    )
    .unwrap();
    let out = dir.join("extracted");
    let rep = extract_container(&zip_path, &out, "arm64-v8a", false).expect("extract large deflate");
    assert_eq!(
        rep.get("files_extracted").and_then(Json::as_i64),
        Some(2)
    );
    assert_eq!(fs::read(out.join("assets/big_bundle.bin")).unwrap(), payload);
    assert_no_staging_leftovers(&dir);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stage1_xapk_extract_inspect_and_plugin_check_end_to_end() {
    let dir = test_temp_dir("stage1-e2e");
    let payload = b"hello-unity-asset";
    let deflated = raw_deflate_blocks(payload);
    let meta_blob = build_synthetic_metadata_v29();

    let base_apk = build_zip(&[
        ZipSpec::stored(
            "assets/bin/Data/Managed/Metadata/global-metadata.dat",
            &meta_blob,
            0o100644,
        ),
        ZipSpec::stored(
            "assets/bin/Data/globalgamemanagers",
            b"\0\0\0\06000.0.61f1\0",
            0o100644,
        ),
        ZipSpec {
            name: "assets/deflated.txt",
            method: 8,
            data: &deflated,
            uncompressed_size: payload.len() as u32,
            crc32: crc32_bytes(payload),
            unix_mode: 0o100644,
        },
    ]);
    let split_arm64 = build_zip(&[
        ZipSpec::stored("lib/arm64-v8a/libil2cpp.so", b"\x7fELF-fake-il2cpp", 0o100755),
        ZipSpec::stored("lib/arm64-v8a/libfmod.so", b"\x7fELF-fake-fmod", 0o100755),
        ZipSpec::stored("lib/armeabi-v7a/libil2cpp.so", b"32bit", 0o100755),
    ]);
    let xapk_path = dir.join("game.xapk");
    fs::write(
        &xapk_path,
        build_zip(&[
            ZipSpec::stored("base.apk", &base_apk, 0o100644),
            ZipSpec::stored("config.arm64_v8a.apk", &split_arm64, 0o100644),
        ]),
    )
    .unwrap();

    // 1. apk inspect
    let insp = inspect_container(&xapk_path).expect("inspect xapk");
    assert_eq!(insp.get("container_kind").and_then(Json::as_str), Some("xapk"));
    assert_eq!(insp.get("has_il2cpp_metadata"), Some(&Json::Bool(true)));
    assert_eq!(
        insp.get("conflicts").and_then(Json::as_array).map(|a| a.len()),
        Some(0)
    );

    // 2. apk extract --preserve-apks
    let out_game = dir.join("extracted");
    let ext = extract_container(&xapk_path, &out_game, "arm64-v8a", true).expect("extract xapk");
    assert_eq!(ext.get("abi_libs_extracted").and_then(Json::as_i64), Some(2));
    assert!(out_game.join("lib/arm64-v8a/libil2cpp.so").is_file());
    assert!(!out_game.join("lib/armeabi-v7a/libil2cpp.so").exists());
    assert_eq!(fs::read(out_game.join("assets/deflated.txt")).unwrap(), payload);
    assert!(out_game.join("apks/base.apk").is_file());
    assert!(out_game.join("apks/config.arm64_v8a.apk").is_file());
    let receipt =
        Json::parse(&fs::read_to_string(out_game.join("apks/source.json")).unwrap()).unwrap();
    assert_eq!(
        receipt.get("containers").and_then(Json::as_array).map(|a| a.len()),
        Some(2)
    );
    assert_no_staging_leftovers(&dir);

    // 3. inspect gamedata -> analysis/
    let analysis_dir = dir.join("analysis");
    assert!(inspect_gamedata(&out_game, &out_game.join("nested")).is_err());
    let summary = inspect_gamedata(&out_game, &analysis_dir).expect("inspect gamedata");
    assert_eq!(
        summary.get("unity_version").and_then(Json::as_str),
        Some("6000.0.61f1")
    );
    assert_eq!(summary.get("scripting_backend").and_then(Json::as_str), Some("il2cpp"));
    assert_eq!(summary.get("metadata_status").and_then(Json::as_str), Some("ok"));
    assert_eq!(summary.get("classes").and_then(Json::as_i64), Some(1));
    assert_eq!(summary.get("methods").and_then(Json::as_i64), Some(1));
    assert_eq!(summary.get("fields").and_then(Json::as_i64), Some(1));

    // 4. plugin-check valid TOML + Lua + set_hfa + string_fallback
    let good_dir = dir.join("plugins_good");
    fs::create_dir_all(&good_dir).unwrap();
    fs::write(
        good_dir.join("rules.toml"),
        r#"
[[il2cpp_patch]]
class = "BloomOptimized"
method = "OnRenderImage"
argc = 2
mode = "temp_override"
field_name = "blurIterations"
expected = 2
value = 1
"#,
    )
    .unwrap();
    fs::write(
        good_dir.join("adapt.lua"),
        r#"
-- os.execute("ignored in comment")
local unity = require("rudroid.unity")
local pos = { x = 1, y = 2 }
local audio = { play = function() end }
local function preload() return "os.execute inside string is safe" end
local _ = pos.x
audio.play()
preload()
unity.rule {
    class = "BloomOptimized",
    method = "OnRenderImage",
    argc = 2,
    field = "blurIterations",
    expected = 2,
    value = 1,
    restore_after_call = true,
}
"#,
    )
    .unwrap();
    let (ok, rep) = check_plugins(&good_dir, Some(&analysis_dir)).expect("check good plugins");
    assert!(ok, "expected good plugins to pass: {}", rep.to_pretty_string());

    let modes_toml = dir.join("modes.toml");
    fs::write(
        &modes_toml,
        r#"
[[il2cpp_patch]]
class = "Camera"
method = "set_rect"
argc = 1
arg = 0
mode = "set_hfa"
hfa = [0.0, 0.0, 1.0, 1.0]

[[il2cpp_patch]]
class = "Shader"
method = "Find"
argc = 1
arg = 0
mode = "string_fallback"
match_string = "Hidden/Heavy"
fallback_string = "Unlit/Color"
"#,
    )
    .unwrap();
    let (ok_modes, rep_modes) = check_plugins(&modes_toml, None).expect("check modes");
    assert!(ok_modes, "{}", rep_modes.to_pretty_string());

    // 5. plugin-check rejects bad field + sandbox violation
    let bad_lua = dir.join("bad.lua");
    fs::write(
        &bad_lua,
        r#"
os.execute("id")
unity.rule {
    class = "BloomOptimized",
    method = "OnRenderImage",
    argc = 2,
    field = "missingField",
    value = 1,
}
"#,
    )
    .unwrap();
    let (ok_bad, rep_bad) = check_plugins(Path::new(&bad_lua), Some(&analysis_dir)).unwrap();
    assert!(!ok_bad);
    let rep_str = rep_bad.to_pretty_string();
    assert!(rep_str.contains("sandbox violation"));
    assert!(rep_str.contains("missingField"));

    let _ = fs::remove_dir_all(&dir);
}


#[test]
fn p0_existing_dir_publish_failure_rolls_back_preserves_user_files_and_retries() {
    let dir = test_temp_dir("existing-rollback");
    let out_dir = dir.join("out");
    fs::create_dir_all(out_dir.join("assets")).unwrap();
    fs::write(out_dir.join("user.cfg"), b"keep-user-cfg").unwrap();
    fs::write(out_dir.join("assets/user_keep.txt"), b"keep-user-asset").unwrap();

    // Prepare a staging dir with multiple entries (files + nested subdir + lib)
    let staging = dir.join("staging");
    fs::create_dir_all(staging.join("assets/sub")).unwrap();
    fs::create_dir_all(staging.join("lib/arm64-v8a")).unwrap();
    fs::write(staging.join("assets/new1.bin"), b"new-one").unwrap();
    fs::write(staging.join("assets/sub/new2.bin"), b"new-two").unwrap();
    fs::write(staging.join("lib/arm64-v8a/libil2cpp.so"), b"\x7fELF64").unwrap();

    // Inject EXDEV (os error 18) on the 3rd move, AFTER assets/new1.bin and assets/sub succeeded.
    let mut attempts = 0usize;
    let err = publish_into_existing_dir_with_mover(&staging, &out_dir, |src, dst| {
        attempts += 1;
        if attempts == 3 {
            return Err(io::Error::from_raw_os_error(18));
        }
        fs::rename(src, dst)
    })
    .unwrap_err();
    assert!(
        err.contains("publish") && attempts == 3,
        "expected failure on 3rd move, got attempts={attempts} err={err}"
    );

    // Every partially moved item must be rolled back, and user files must remain intact.
    assert!(
        !out_dir.join("assets/new1.bin").exists(),
        "assets/new1.bin was not rolled back"
    );
    assert!(
        !out_dir.join("assets/sub").exists(),
        "assets/sub was not rolled back"
    );
    assert!(!out_dir.join("lib").exists(), "lib should not exist");
    assert_eq!(fs::read(out_dir.join("user.cfg")).unwrap(), b"keep-user-cfg");
    assert_eq!(
        fs::read(out_dir.join("assets/user_keep.txt")).unwrap(),
        b"keep-user-asset"
    );

    // Retry with normal rename into the exact same directory must succeed without leftovers blocking it.
    publish_into_existing_dir_with_mover(&staging, &out_dir, |src, dst| fs::rename(src, dst))
        .expect("retry publish into existing dir should succeed");
    assert_eq!(fs::read(out_dir.join("user.cfg")).unwrap(), b"keep-user-cfg");
    assert_eq!(
        fs::read(out_dir.join("assets/user_keep.txt")).unwrap(),
        b"keep-user-asset"
    );
    assert_eq!(fs::read(out_dir.join("assets/new1.bin")).unwrap(), b"new-one");
    assert_eq!(
        fs::read(out_dir.join("assets/sub/new2.bin")).unwrap(),
        b"new-two"
    );
    assert_eq!(
        fs::read(out_dir.join("lib/arm64-v8a/libil2cpp.so")).unwrap(),
        b"\x7fELF64"
    );

    // Also verify end-to-end extract_container into an existing dir leaves no hidden staging dir inside it.
    let out2 = dir.join("out2");
    fs::create_dir_all(&out2).unwrap();
    fs::write(out2.join("existing_note.txt"), b"untouched").unwrap();
    let apk_path = dir.join("ok.apk");
    fs::write(
        &apk_path,
        build_zip(&[
            ZipSpec::stored("lib/arm64-v8a/libil2cpp.so", b"\x7fELF64", 0o100755),
            ZipSpec::stored("assets/test.bin", b"ok", 0o100644),
        ]),
    )
    .unwrap();
    extract_container(&apk_path, &out2, "arm64-v8a", false).expect("extract into existing dir");
    assert_eq!(fs::read(out2.join("existing_note.txt")).unwrap(), b"untouched");
    assert_eq!(fs::read(out2.join("assets/test.bin")).unwrap(), b"ok");
    assert_no_staging_leftovers(&out2);
    assert_no_staging_leftovers(&dir);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn p1_xapk_work_dir_per_split_cleanup_and_temp_budget() {
    let dir = test_temp_dir("xapk-workdir");
    let work_dir = dir.join("disk_work");
    let blob_a = vec![0x41u8; 18 * 1024];
    let blob_b = vec![0x42u8; 18 * 1024];
    let blob_c = vec![0x43u8; 18 * 1024];

    let s1 = build_zip(&[
        ZipSpec::stored("lib/arm64-v8a/libil2cpp.so", b"\x7fELF64", 0o100755),
        ZipSpec::stored("assets/a.bin", &blob_a, 0o100644),
    ]);
    let s2 = build_zip(&[ZipSpec::stored("assets/b.bin", &blob_b, 0o100644)]);
    let s3 = build_zip(&[ZipSpec::stored("assets/c.bin", &blob_c, 0o100644)]);
    let xapk_path = dir.join("three_splits.xapk");
    fs::write(
        &xapk_path,
        build_zip(&[
            ZipSpec::stored("base.apk", &s1, 0o100644),
            ZipSpec::stored("split_b.apk", &s2, 0o100644),
            ZipSpec::stored("split_c.apk", &s3, 0o100644),
        ]),
    )
    .unwrap();

    // 1. Temp budget smaller than a single split (~18 KiB) must reject before writing it.
    let tight_inspect = InspectOptions {
        work_dir: Some(work_dir.clone()),
        limits: ExtractLimits {
            max_temp_bytes: 8 * 1024,
            ..ExtractLimits::default()
        },
    };
    let err = inspect_container_with_options(&xapk_path, &tight_inspect).unwrap_err();
    assert!(err.contains("temp budget"), "unexpected err: {err}");
    assert_eq!(fs::read_dir(&work_dir).unwrap().count(), 0);

    // 2. Temp budget large enough for ONE split (28 KiB) but smaller than ALL 3 combined (~55 KiB)
    //    succeeds for both inspect and non-preserved extract, leaving work_dir empty afterward.
    let single_split_limits = ExtractLimits {
        max_temp_bytes: 28 * 1024,
        ..ExtractLimits::default()
    };
    let insp = inspect_container_with_options(
        &xapk_path,
        &InspectOptions {
            work_dir: Some(work_dir.clone()),
            limits: single_split_limits,
        },
    )
    .expect("inspect with single-split temp budget");
    assert_eq!(insp.get("asset_count").and_then(Json::as_i64), Some(3));
    assert_eq!(fs::read_dir(&work_dir).unwrap().count(), 0);

    let out = dir.join("extracted");
    let mut ext_opts = ExtractOptions::new("arm64-v8a", false);
    ext_opts.work_dir = Some(work_dir.clone());
    ext_opts.limits = single_split_limits;
    extract_container_with_options(&xapk_path, &out, &ext_opts)
        .expect("extract with explicit work-dir and per-split cleanup");
    assert_eq!(fs::read(out.join("assets/a.bin")).unwrap().len(), 18 * 1024);
    assert_eq!(fs::read(out.join("assets/b.bin")).unwrap().len(), 18 * 1024);
    assert_eq!(fs::read(out.join("assets/c.bin")).unwrap().len(), 18 * 1024);
    assert_eq!(fs::read_dir(&work_dir).unwrap().count(), 0);
    assert_no_staging_leftovers(&dir);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn p1_configurable_limits_and_pre_write_remaining_budget() {
    assert_eq!(parse_byte_size("1024").unwrap(), 1024);
    assert_eq!(parse_byte_size("64K").unwrap(), 64 * 1024);
    assert_eq!(parse_byte_size("512m").unwrap(), 512 * 1024 * 1024);
    assert_eq!(parse_byte_size("4GiB").unwrap(), 4 * 1024 * 1024 * 1024);
    assert!(parse_byte_size("10T").is_err());

    let dir = test_temp_dir("limits");
    let part1 = vec![0x11u8; 6 * 1024];
    let part2 = vec![0x22u8; 6 * 1024];
    let apk_path = dir.join("multi.apk");
    fs::write(
        &apk_path,
        build_zip(&[
            ZipSpec::stored("lib/arm64-v8a/libil2cpp.so", b"\x7fELF64", 0o100755),
            ZipSpec::stored("assets/p1.bin", &part1, 0o100644),
            ZipSpec::stored("assets/p2.bin", &part2, 0o100644),
        ]),
    )
    .unwrap();

    // 1. max_entries override rejects when too low
    let out_ent = dir.join("out_ent");
    let mut opts = ExtractOptions::new("arm64-v8a", false);
    opts.limits.max_entries = 2;
    assert!(extract_container_with_options(&apk_path, &out_ent, &opts).is_err());
    assert!(!out_ent.exists());

    // 2. max_member_bytes override rejects single 6 KiB entry when cap is 4 KiB
    let out_mem = dir.join("out_mem");
    let mut opts = ExtractOptions::new("arm64-v8a", false);
    opts.limits.max_member_bytes = 4 * 1024;
    let err_m = extract_container_with_options(&apk_path, &out_mem, &opts).unwrap_err();
    assert!(err_m.contains("per-member limit"), "got: {err_m}");
    assert!(!out_mem.exists());

    // 3. Pre-write remaining total budget check rejects p2 (6 KiB) when only ~2 KiB remains of 8 KiB cap
    let out_tot = dir.join("out_tot");
    let mut opts = ExtractOptions::new("arm64-v8a", false);
    opts.limits.max_total_bytes = 8 * 1024;
    let err_t = extract_container_with_options(&apk_path, &out_tot, &opts).unwrap_err();
    assert!(err_t.contains("remaining total budget"), "got: {err_t}");
    assert!(!out_tot.exists());
    assert_no_staging_leftovers(&dir);

    // 4. Raising limits via overrides succeeds cleanly
    let out_ok = dir.join("out_ok");
    let mut opts = ExtractOptions::new("arm64-v8a", false);
    opts.limits.max_entries = 16;
    opts.limits.max_member_bytes = 8 * 1024;
    opts.limits.max_total_bytes = 16 * 1024;
    extract_container_with_options(&apk_path, &out_ok, &opts).expect("extract with raised limits");
    assert_eq!(fs::read(out_ok.join("assets/p2.bin")).unwrap().len(), 6 * 1024);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stage1_xapk_manifest_pad_layout_and_full_base() {
    let dir = test_temp_dir("xapk-pad");
    let base_apk = build_zip(&[
        ZipSpec::stored("AndroidManifest.xml", b"base-manifest", 0o100644),
        ZipSpec::stored("classes.dex", b"dex-bytes", 0o100644),
        ZipSpec::stored("META-INF/CERT.RSA", b"cert-bytes", 0o100644),
        ZipSpec::stored("assets/bin/Data/data.unity3d", b"UnityFS", 0o100644),
    ]);
    let abi_apk = build_zip(&[
        ZipSpec::stored("lib/arm64-v8a/libil2cpp.so", b"\x7fELF64", 0o100755),
        ZipSpec::stored("lib/x86_64/libwrong.so", b"\x7fELF-x86", 0o100755),
    ]);
    let pad_apk = build_zip(&[
        ZipSpec::stored("AndroidManifest.xml", b"pad-manifest", 0o100644),
        ZipSpec::stored("assets/AssetBundles/a.ab", b"UnityFS-PAD", 0o100644),
    ]);
    let manifest_json = br#"{
  "xapk_version": 2,
  "package_name": "com.example.padgame",
  "version_code": "100",
  "version_name": "1.0.0",
  "split_apks": [
    {"file": "com.example.padgame.apk", "id": "base"},
    {"file": "config.arm64_v8a.apk", "id": "config.arm64_v8a"},
    {"file": "UnityDataAssetPack.apk", "id": "UnityDataAssetPack"}
  ]
}"#;
    let xapk_path = dir.join("pad_game.xapk");
    fs::write(
        &xapk_path,
        build_zip(&[
            ZipSpec::stored("com.example.padgame.apk", &base_apk, 0o100644),
            ZipSpec::stored("config.arm64_v8a.apk", &abi_apk, 0o100644),
            ZipSpec::stored("UnityDataAssetPack.apk", &pad_apk, 0o100644),
            ZipSpec::stored("manifest.json", manifest_json, 0o100644),
        ]),
    )
    .unwrap();

    // 1. inspect recognizes manifest.json metadata and PAD split role
    let insp = inspect_container(&xapk_path).expect("inspect pad xapk");
    assert_eq!(
        insp.get("package_name").and_then(Json::as_str),
        Some("com.example.padgame")
    );
    let splits = insp.get("splits").and_then(Json::as_array).unwrap();
    assert_eq!(splits.len(), 3);
    assert_eq!(splits[0].get("role").and_then(Json::as_str), Some("base"));
    assert_eq!(splits[1].get("role").and_then(Json::as_str), Some("config"));
    assert_eq!(
        splits[2].get("role").and_then(Json::as_str),
        Some("asset_pack")
    );

    // 2. extract with --full-base + --preserve-apks + default PAD assetpacks layout
    let out_pad = dir.join("out_pad");
    let mut opts = ExtractOptions::new("arm64-v8a", true);
    opts.full_base = true;
    opts.pad_layout = PadLayout::AssetPacks;
    extract_container_with_options(&xapk_path, &out_pad, &opts).expect("extract pad xapk");
    assert_eq!(fs::read(out_pad.join("AndroidManifest.xml")).unwrap(), b"base-manifest");
    assert_eq!(fs::read(out_pad.join("classes.dex")).unwrap(), b"dex-bytes");
    assert_eq!(fs::read(out_pad.join("META-INF/CERT.RSA")).unwrap(), b"cert-bytes");
    assert_eq!(
        fs::read(out_pad.join("assetpacks/UnityDataAssetPack/assets/AssetBundles/a.ab")).unwrap(),
        b"UnityFS-PAD"
    );
    assert!(!out_pad.join("assets/AssetBundles/a.ab").exists());
    assert!(!out_pad.join("lib/x86_64/libwrong.so").exists());
    assert!(out_pad.join("apks/base.apk").is_file());
    assert!(out_pad.join("apks/config.arm64_v8a.apk").is_file());
    assert!(out_pad.join("apks/UnityDataAssetPack.apk").is_file());
    let receipt =
        Json::parse(&fs::read_to_string(out_pad.join("apks/source.json")).unwrap()).unwrap();
    assert_eq!(
        receipt.get("preservation").and_then(Json::as_str),
        Some("original-xapk-container-bytes")
    );

    // 3. explicit --pad-layout flat merges PAD assets into top-level assets/
    let out_flat = dir.join("out_flat");
    let mut flat_opts = ExtractOptions::new("arm64-v8a", false);
    flat_opts.pad_layout = PadLayout::Flat;
    extract_container_with_options(&xapk_path, &out_flat, &flat_opts).expect("extract flat xapk");
    assert_eq!(
        fs::read(out_flat.join("assets/AssetBundles/a.ab")).unwrap(),
        b"UnityFS-PAD"
    );
    assert!(!out_flat.join("classes.dex").exists());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn metadata_v31_36byte_methods_and_assetpack_native_libs() {
    let dir = test_temp_dir("v31-meta-and-libs");
    // Build a Unity 6 (metadata v31) blob with 8 methods (8 * 36 = 288 bytes, also divisible by 32!).
    let mut strings = Vec::new();
    let mut add_str = |s: &str| -> i32 {
        let off = strings.len() as i32;
        strings.extend_from_slice(s.as_bytes());
        strings.push(0);
        off
    };
    let s_empty = add_str("");
    let s_asm = add_str("Assembly-CSharp.dll");
    let s_cls = add_str("CameraRig");
    let s_meth = add_str("Tick");
    let s_field = add_str("zoomScale");

    let mut image = vec![0u8; 40];
    image[0..4].copy_from_slice(&s_asm.to_le_bytes());
    image[8..12].copy_from_slice(&0i32.to_le_bytes());
    image[12..16].copy_from_slice(&1i32.to_le_bytes());

    let mut field = vec![0u8; 12];
    field[0..4].copy_from_slice(&s_field.to_le_bytes());
    field[4..8].copy_from_slice(&1i32.to_le_bytes());

    // 8 methods * 36 bytes = 288 bytes (divisible by both 32 and 36!)
    let mut methods = Vec::new();
    for _ in 0..8 {
        let mut m = vec![0u8; 36];
        m[0..4].copy_from_slice(&s_meth.to_le_bytes());
        m[4..8].copy_from_slice(&0i32.to_le_bytes());
        m[28..30].copy_from_slice(&0x0016u16.to_le_bytes()); // static
        m[34..36].copy_from_slice(&3u16.to_le_bytes()); // argc = 3
        methods.extend_from_slice(&m);
    }

    let mut typedef = vec![0u8; 88];
    typedef[0..4].copy_from_slice(&s_cls.to_le_bytes());
    typedef[4..8].copy_from_slice(&s_empty.to_le_bytes());
    typedef[32..36].copy_from_slice(&0i32.to_le_bytes());
    typedef[68..70].copy_from_slice(&1u16.to_le_bytes());

    let header_len = 256usize;
    let str_off = header_len;
    let methods_off = str_off + strings.len();
    let fields_off = methods_off + methods.len();
    let types_off = fields_off + field.len();
    let images_off = types_off + typedef.len();

    let mut blob = vec![0u8; header_len];
    blob[0..4].copy_from_slice(&0xFAB1_1BAFu32.to_le_bytes());
    blob[4..8].copy_from_slice(&31u32.to_le_bytes());
    let mut put_pair = |off: usize, o: usize, s: usize| {
        blob[off..off + 4].copy_from_slice(&(o as i32).to_le_bytes());
        blob[off + 4..off + 8].copy_from_slice(&(s as i32).to_le_bytes());
    };
    put_pair(24, str_off, strings.len());
    put_pair(48, methods_off, methods.len());
    put_pair(96, fields_off, field.len());
    put_pair(160, types_off, typedef.len());
    put_pair(168, images_off, image.len());
    blob.extend_from_slice(&strings);
    blob.extend_from_slice(&methods);
    blob.extend_from_slice(&field);
    blob.extend_from_slice(&typedef);
    blob.extend_from_slice(&image);

    let meta_path = dir.join("global-metadata.dat");
    fs::write(&meta_path, &blob).unwrap();
    let rep = rudroid_unity_tools::metadata::parse_il2cpp_metadata(&meta_path).unwrap();
    assert_eq!(rep.status, "ok");
    assert_eq!(rep.version, Some(31));
    assert_eq!(rep.methods.len(), 8);
    assert_eq!(rep.methods[0].get("argc").and_then(Json::as_i64), Some(3));
    assert_eq!(rep.methods[0].get("static"), Some(&Json::Bool(true)));
    assert_eq!(rep.fields.len(), 1);
    assert_eq!(
        rep.fields[0].get("name").and_then(Json::as_str),
        Some("zoomScale")
    );

    // Non-config feature split containing native ABI libs must not drop lib/<abi>/*.so
    let base_apk = build_zip(&[ZipSpec::stored("assets/base.bin", b"base", 0o100644)]);
    let feature_apk = build_zip(&[
        ZipSpec::stored("lib/arm64-v8a/libil2cpp.so", b"\x7fELF64", 0o100755),
        ZipSpec::stored("assets/pack.bin", b"pack", 0o100644),
    ]);
    let manifest_json = br#"{
  "split_apks": [
    {"file": "base.apk", "id": "base"},
    {"file": "feature_native.apk", "id": "feature_native"}
  ]
}"#;
    let xapk = dir.join("feature_libs.xapk");
    fs::write(
        &xapk,
        build_zip(&[
            ZipSpec::stored("base.apk", &base_apk, 0o100644),
            ZipSpec::stored("feature_native.apk", &feature_apk, 0o100644),
            ZipSpec::stored("manifest.json", manifest_json, 0o100644),
        ]),
    )
    .unwrap();
    let out = dir.join("out");
    extract_container(&xapk, &out, "arm64-v8a", false).expect("extract feature split libs");
    assert_eq!(fs::read(out.join("lib/arm64-v8a/libil2cpp.so")).unwrap(), b"\x7fELF64");
    assert_eq!(
        fs::read(out.join("assetpacks/feature_native/assets/pack.bin")).unwrap(),
        b"pack"
    );

    let _ = fs::remove_dir_all(&dir);
}
