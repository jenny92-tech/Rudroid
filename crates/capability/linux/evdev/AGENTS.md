# Linux evdev discovery

`lib.rs` owns enumeration of numeric sysfs event nodes, device names, kernel
input identities and checked opens. The synchronous ABI in `evdev.h` borrows
callback strings and transfers an opened fd to the caller. Device selection,
timeouts, process ownership and input decoding belong to the caller.

Build with the fixed Rust wrapper's `evdev` action. Je-Wine loads the shared
object from its executable runtime mount. Standalone Handheld Probe links the
static library so it can install a single `handheld-event` binary.
