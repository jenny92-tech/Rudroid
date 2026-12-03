# Linux procfs memory counters

## Role

Measure kernel memory counters once per request for Unity and NX. This port of the NX memory guard's Linux measurement retains its MIT notice. Counters are unsigned KiB. Missing fields, zero and read errors are distinct.

## Design

The Rust crate reads through a privately owned libc stream with a fixed line buffer. NX stops at its requested field. Unity samples the supported fields together with its 16 KiB input cap. The caller owns fallback, byte conversion, reserve and failure policy.

## Constraints

NX's GNU Make/sysroot and its fixed cross image have no Rust compiler. They assemble the checked-in AArch64 binding of the same Rust source. It reserves x18, unwinds nowhere across C, needs only libc and uses no allocator in Rust. Recreate it with the fixed Docker entry documented in BUILD-DOCKER. Keep both source hashes and byte-for-byte regeneration under test.

## Contents

| File | Responsibility |
|---|---|
| `src/lib.rs` | Counter grammar, Linux stream ownership and units |
| `nx.rs`, `nx_meminfo.S` | C entry and its compiler-generated GNU assembler source |
| `emit.sh`, `tests/` | Deterministic compilation, actual guard and error fixtures |
| `LICENSE` | NX Linux MIT notice |

Handheld Probe’s optional `handheld-memory` example returns the present kernel counters in KiB for read-only diagnostics. Its CLI is maintained under `project/handheld_probe/helpers/` and retains that project’s CC BY-NC-SA 4.0 terms.
