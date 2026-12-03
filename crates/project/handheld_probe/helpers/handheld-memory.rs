// SPDX-License-Identifier: CC-BY-NC-SA-4.0
// INPUT:  /proc/meminfo from the Linux proc-memory capability.
// OUTPUT: Kernel KiB counters present in a successful snapshot.
// POS:    Optional native measurement provider for handheld_probe diagnostics.
use rudroid_linux_proc_memory::MemInfo;

fn main() {
    let info = MemInfo::read().unwrap_or_else(|error| {
        eprintln!("cannot read /proc/meminfo: {error:?}");
        std::process::exit(1)
    });
    for (name, value) in [
        ("MemTotal", info.total),
        ("MemAvailable", info.available),
        ("MemFree", info.free),
        ("SwapTotal", info.swap_total),
        ("SwapFree", info.swap_free),
    ] {
        if let Some(kib) = value {
            println!("{name}: {kib} kB");
        }
    }
}
