//! INPUT:  synthetic driver fingerprints, GLSL program sources, corpus entries and temp directories
//! OUTPUT:  fingerprint isolation, checksum validation, atomic disk store, corpus and stamp regressions
//! POS:    verifies `shader_cache` invariants without needing a physical Mali/Wayland display
use super::*;
use crate::shader_policy::Policy;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rudroid-shader-cache-{name}-{}-{nanos}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn sample_fingerprint(renderer: &str, formats: Vec<u32>, policy: Policy) -> DriverFingerprint {
    DriverFingerprint::new(
        "ARM".into(),
        renderer.into(),
        "OpenGL ES 3.2 v1.r32p1".into(),
        "OpenGL ES GLSL ES 3.20".into(),
        formats,
        policy,
    )
}

fn sample_program(vs: &str, fs: &str, bindings: Vec<(&str, u32)>) -> ProgramSource {
    ProgramSource::canonical(
        vec![
            ShaderStage {
                kind: 0x8b31,
                source: vs.into(),
            },
            ShaderStage {
                kind: 0x8b30,
                source: fs.into(),
            },
        ],
        bindings
            .into_iter()
            .map(|(name, index)| AttribBinding {
                name: name.into(),
                index,
            })
            .collect(),
    )
    .unwrap()
}

#[test]
fn driver_fingerprint_changes_on_driver_formats_or_policy() {
    let base = sample_fingerprint("Mali-G52", vec![0x8f61, 0x8f62], Policy::default());
    let reordered_formats =
        sample_fingerprint("Mali-G52", vec![0x8f62, 0x8f61, 0x8f61], Policy::default());
    assert_eq!(base.id(), reordered_formats.id());
    assert_eq!(base.id().len(), 16);

    let other_gpu = sample_fingerprint("Mali-G31", vec![0x8f61, 0x8f62], Policy::default());
    assert_ne!(base.id(), other_gpu.id());

    let other_format = sample_fingerprint("Mali-G52", vec![0x8f61], Policy::default());
    assert_ne!(base.id(), other_format.id());

    let other_policy = sample_fingerprint(
        "Mali-G52",
        vec![0x8f61, 0x8f62],
        Policy {
            gles2: false,
            refraction: true,
            skip: true,
        },
    );
    assert_ne!(base.id(), other_policy.id());
}

#[test]
fn program_key_is_stage_order_independent_and_binding_sensitive() {
    let p1 = ProgramSource::canonical(
        vec![
            ShaderStage {
                kind: 0x8b31,
                source: "void main(){}".into(),
            },
            ShaderStage {
                kind: 0x8b30,
                source: "void main(){gl_FragColor=vec4(1.0);}".into(),
            },
        ],
        vec![
            AttribBinding {
                name: "in_POS".into(),
                index: 0,
            },
            AttribBinding {
                name: "in_UV".into(),
                index: 1,
            },
        ],
    )
    .unwrap();
    let p2 = ProgramSource::canonical(
        vec![
            ShaderStage {
                kind: 0x8b30,
                source: "void main(){gl_FragColor=vec4(1.0);}".into(),
            },
            ShaderStage {
                kind: 0x8b31,
                source: "void main(){}".into(),
            },
        ],
        vec![
            AttribBinding {
                name: "in_UV".into(),
                index: 1,
            },
            AttribBinding {
                name: "in_POS".into(),
                index: 0,
            },
        ],
    )
    .unwrap();
    assert_eq!(p1.key(), p2.key());

    let different_binding = sample_program(
        "void main(){}",
        "void main(){gl_FragColor=vec4(1.0);}",
        vec![("in_POS", 2), ("in_UV", 1)],
    );
    assert_ne!(p1.key(), different_binding.key());
}

#[test]
fn binary_codec_rejects_corrupted_truncated_or_empty_payloads() {
    assert!(encode_binary(0x8f61, &[]).is_none());
    let encoded = encode_binary(0x8f61, b"mali-binary-payload").unwrap();
    let decoded = decode_binary(&encoded).unwrap();
    assert_eq!(decoded.format, 0x8f61);
    assert_eq!(decoded.bytes, b"mali-binary-payload");

    let mut flipped = encoded.clone();
    *flipped.last_mut().unwrap() ^= 0x01;
    assert!(decode_binary(&flipped).is_none());

    let truncated = &encoded[..encoded.len() - 1];
    assert!(decode_binary(truncated).is_none());

    let mut bad_magic = encoded.clone();
    bad_magic[0] = b'X';
    assert!(decode_binary(&bad_magic).is_none());
}

#[test]
fn disk_store_saves_loads_evicts_corrupt_and_enforces_budget() {
    let dir = temp_dir("store");
    let fp = sample_fingerprint("Mali-G52", vec![0x8f61], Policy::default());
    let mut store = DiskStore::open(&dir, fp, 2, 256).unwrap();
    assert!(store.dir().join("fingerprint.txt").is_file());

    let p1 = sample_program("vs1", "fs1", vec![]);
    let p2 = sample_program("vs2", "fs2", vec![]);
    let p3 = sample_program("vs3", "fs3", vec![]);

    // Unsupported format is refused.
    assert!(!store.save(&p1.key(), 0x9999, b"payload-1"));
    assert!(store.save(&p1.key(), 0x8f61, b"payload-1"));
    assert_eq!(
        store.load(&p1.key()),
        Some(CachedBinary {
            format: 0x8f61,
            bytes: b"payload-1".to_vec()
        })
    );

    // Corrupting the on-disk file triggers self-eviction on load.
    let path1 = store.entry_path(&p1.key());
    fs::write(&path1, b"RSHBcorrupted").unwrap();
    assert!(store.load(&p1.key()).is_none());
    assert!(!path1.exists());

    // Re-open with tight entry cap = 2; third unique entry is refused.
    let mut capped = DiskStore::open(
        &dir,
        sample_fingerprint("Mali-G52", vec![0x8f61], Policy::default()),
        2,
        1024,
    )
    .unwrap();
    assert!(capped.save(&p1.key(), 0x8f61, b"aaa"));
    assert!(capped.save(&p2.key(), 0x8f61, b"bbb"));
    assert!(!capped.save(&p3.key(), 0x8f61, b"ccc"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn corpus_roundtrips_deduplicates_and_stamp_tracks_driver_and_corpus_changes() {
    let dir = temp_dir("corpus-stamp");
    let corpus_path = dir.join("silksong.rshc");

    let mut corpus = Corpus::default();
    let p1 = sample_program("vsA", "fsA", vec![("a_pos", 0)]);
    let p2 = sample_program("vsB", "fsB", vec![]);
    assert!(corpus.insert(p1.clone()));
    assert!(!corpus.insert(p1.clone()));
    assert!(corpus.insert(p2.clone()));
    assert_eq!(corpus.len(), 2);
    corpus.save_file(&corpus_path).unwrap();

    let loaded = Corpus::load_file(&corpus_path).unwrap();
    assert_eq!(loaded.entries(), corpus.entries());

    let fp_a = sample_fingerprint("Mali-G52", vec![0x8f61], Policy::default());
    let store_a = DiskStore::open(&dir, fp_a.clone(), 64, 1024 * 1024).unwrap();
    assert_eq!(
        store_a.check_corpus_stamp(&corpus_path),
        StampStatus::NeedsPrecompile("stamp missing")
    );
    store_a.write_corpus_stamp(&corpus_path, 2, 2, 0, 0).unwrap();
    assert_eq!(store_a.check_corpus_stamp(&corpus_path), StampStatus::UpToDate);

    // Updating the corpus invalidates the stamp immediately.
    let mut updated = loaded;
    updated.insert(sample_program("vsC", "fsC", vec![]));
    updated.save_file(&corpus_path).unwrap();
    assert_eq!(
        store_a.check_corpus_stamp(&corpus_path),
        StampStatus::NeedsPrecompile("corpus hash changed")
    );

    // Moving the card to another GPU/driver fingerprint gets a separate dir and needs precompile.
    let fp_b = sample_fingerprint("Mali-G31", vec![0x8f61], Policy::default());
    let store_b = DiskStore::open(&dir, fp_b, 64, 1024 * 1024).unwrap();
    assert_ne!(store_a.dir(), store_b.dir());
    assert_eq!(
        store_b.check_corpus_stamp(&corpus_path),
        StampStatus::NeedsPrecompile("stamp missing")
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn reject_breaker_disables_cache_after_three_consecutive_rejects() {
    let dir = temp_dir("breaker");
    let fp = sample_fingerprint("Mali-G52", vec![0x8f61], Policy::default());
    let mut store = DiskStore::open(&dir, fp, 64, 1024 * 1024).unwrap();
    let p = sample_program("vsX", "fsX", vec![]);
    let key = p.key();
    assert!(store.save(&key, 0x8f61, b"bad-binary"));

    let state = RuntimeState {
        store: Some(store),
        corpus: None,
        consecutive_rejects: AtomicU32::new(0),
        binary_disabled: AtomicBool::new(false),
        metrics: Metrics::default(),
    };
    {
        let mut slot = RUNTIME.lock().unwrap();
        *slot = Some(state);
    }
    assert!(lookup(&key).is_some());
    record_reject(&key);
    assert!(should_retrieve_binary());
    record_reject(&key);
    assert!(should_retrieve_binary());
    record_reject(&key);
    assert!(!should_retrieve_binary());
    assert!(lookup(&key).is_none());

    let _ = RUNTIME.lock().unwrap().take();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn startup_brand_progress_vertices_produce_bounded_valid_triangles() {
    let empty = crate::startup_brand::progress_vertices(720, 480, 0, 100, 0.0);
    let mid = crate::startup_brand::progress_vertices(720, 480, 42, 100, 0.35);
    let done = crate::startup_brand::progress_vertices(720, 480, 100, 100, 1.25);
    for batch in [&empty, &mid, &done] {
        assert!(!batch.is_empty());
        assert_eq!(batch.len() % 3, 0, "vertex stream must consist of triangles");
        assert!(batch.iter().all(|v| v.iter().all(|c| c.is_finite())));
    }
    // Mid/done frames include filled bar + animated shimmer quads (-5.0 and -6.0).
    assert!(mid.iter().any(|v| (v[2] + 4.0).abs() < 0.01));
    assert!(mid.iter().any(|v| (v[2] + 5.0).abs() < 0.01));
    assert!(mid.iter().any(|v| (v[2] + 6.0).abs() < 0.01));
    // Zero-progress frame draws track (-4.0) without fill/shimmer.
    assert!(empty.iter().any(|v| (v[2] + 4.0).abs() < 0.01));
    assert!(!empty.iter().any(|v| (v[2] + 5.0).abs() < 0.01));
}
