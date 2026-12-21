//! INPUT: monotonic presentation clock and per-experiment start time
//! OUTPUT: balanced ABBA / BAAB measurement windows
//! POS: cross-engine diagnostic timing, called only by opted-in experiments
// Keep load, device clocks and scene identical across paired intervals.
// Ignore the first 5 s, then use ABBA followed by BAAB to balance order.
fn crossover(seconds: u64) -> bool {
    matches!(seconds.checked_sub(5).map(|s| s / 4), Some(1 | 2 | 4 | 7))
}
pub fn paired_window(start: &std::sync::OnceLock<u64>, label: &str) -> bool {
    let ns = crate::clock::monotonic_nanos();
    if ns <= 0 {
        return false;
    }
    let ns = ns as u64;
    let first = start.get_or_init(|| {
        eprintln!("[{label}] crossover_ns={ns}");
        ns
    });
    crossover(ns.saturating_sub(*first) / 1_000_000_000)
}

#[cfg(test)]
#[path = "../tests/unit/crossover.rs"]
mod tests;
