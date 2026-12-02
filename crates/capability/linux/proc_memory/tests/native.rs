//! INPUT:  The fixed Linux compiler, committed Make binding, synthetic procfs and real consumer.
//! OUTPUT:  Checked Rust-to-C correspondence, fatal invalid counters and a real exit-75 receipt.
//! POS:    Exercises the C guard without any original game, guest or GPU allocation.
#![cfg(all(target_os = "linux", target_arch = "aarch64"))]
use rudroid_linux_proc_memory::{MemInfo, ReadError};
use std::{ffi::CString, fs, path::Path, process::Command};

#[test]
fn kernel_fields_preserve_zero_units_and_range() {
    let info = MemInfo::parse(b"MemTotal: 18446744073709551615 kB\nMemFree: 0 kB\nMemAvailable: 1 MB\nSwapTotal: 18446744073709551616 kB\nSwapFree: -1 kB\n");
    assert_eq!(info.total, Some(u64::MAX));
    assert_eq!(info.free, Some(0));
    assert_eq!(
        (info.available, info.swap_total, info.swap_free),
        (None, None, None)
    );
    assert!(matches!(
        MemInfo::read_from(c"/proc/no-such-meminfo-fixture"),
        Err(ReadError::Io(2))
    ));
}

#[test]
fn independent_make_binding_matches_rust_and_runs_guard() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let temp = std::env::temp_dir().join(format!("proc-memory-{}", std::process::id()));
    fs::create_dir(&temp).unwrap();
    let asm = temp.join("nx_meminfo.S");
    assert!(Command::new("sh")
        .arg(root.join("emit.sh"))
        .arg(&asm)
        .status()
        .unwrap()
        .success());
    assert_eq!(
        fs::read(&asm).unwrap(),
        fs::read(root.join("nx_meminfo.S")).unwrap()
    );
    let nx = root.join("../../../project/nx_loader/dm/linux");
    let exe = temp.join("guard");
    assert!(Command::new("cc")
        .arg("-D_GNU_SOURCE")
        .arg(nx.join("tests/memory_guard.c"))
        .arg(nx.join("memory_guard.c"))
        .arg(&asm)
        .arg(root.join("tests/redirect.c"))
        .arg("-Wl,--wrap=fopen")
        .arg("-o")
        .arg(&exe)
        .status()
        .unwrap()
        .success());
    let fixture = temp.join("meminfo");
    let run = || {
        Command::new(&exe)
            .env("FIXTURE_MEMINFO", &fixture)
            .current_dir(&temp)
            .output()
            .unwrap()
    };
    assert!(String::from_utf8_lossy(&run().stderr).contains("cannot read MemTotal"));
    for (body, expected) in [
        ("MemFree: 512 kB\n", "invalid MemTotal"),
        ("MemTotal: 0 kB\n", "invalid MemTotal"),
        ("MemTotal: 18014398509481984 kB\n", "invalid MemTotal"),
        (
            "MemTotal: 1048576 kB\nMemFree: 800000 kB\n",
            "invalid MemAvailable",
        ),
        (
            "MemTotal: 1048576 kB\nMemAvailable: -1 kB\n",
            "invalid MemAvailable",
        ),
    ] {
        fs::write(&fixture, body).unwrap();
        let out = run();
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains(expected));
    }
    fs::write(&fixture, "MemTotal: 1048576 kB\nMemAvailable: 800000 kB\n").unwrap();
    let out = run();
    assert_eq!(out.status.code(), Some(75));
    assert!(String::from_utf8_lossy(&out.stderr).contains("available=819200000 reserve=134217728"));
    fs::write(&fixture, vec![b'x'; 16384]).unwrap();
    let path = CString::new(fixture.as_os_str().as_encoded_bytes()).unwrap();
    assert_eq!(MemInfo::read_from(&path), Err(ReadError::TooLarge));
    fs::remove_dir_all(temp).unwrap();
}
