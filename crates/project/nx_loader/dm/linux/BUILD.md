# Build and validate

The native build needs an ARM64 GNU/Linux compiler/sysroot, SDL2 and zlib development libraries, Vulkan headers, Make and Python 3. Game files are not needed to compile the runtime.

From the Rudroid root, first run `cd crates/project/nx_loader`. These Make targets use the NX builder independently of Cargo. Keep the Rudroid checkout layout: the wrappers mount NX and the shared Linux sources from `build_revision.py::shared_inputs` read-only. Only the BC admission header is needed from `vulkan_bc/`. The package gate reads the same sources from that checkout.

## Existing cross-build environment

The maintained container entry reuses the existing `bogo-builder:dev` linux/amd64 image. It never pulls or creates an image. Set `D2R_VULKAN_HEADERS` to an existing Vulkan-Headers `include/` directory; the probe targets also need the target Vulkan loader at `dm/linux/out/target-libs/libvulkan.so.1`.

```sh
D2R_GAME_BUILD=94012 D2R_VULKAN_HEADERS=/path/to/Vulkan-Headers/include bash dm/linux/build.sh
```

For the three D2R runtimes (Vulkan video/novideo and experimental GLES novideo), append `--runtimes` to the command. These targets do not link the target Vulkan loader at build time. The Launcher Pack classic 2G entry expects build 94012 and Vulkan novideo. Both [Soul Knight builds](soulknight_ns/README.md) accept the same Vulkan header directory.

The wrapper uses a read-only source mount, the fixed `d2r-linux-build` container name, 2 CPUs and 4 GiB. `--host-only` builds the diagnostic CPU host. Production runtime targets use `NDEBUG`, strip debug/symbol tables and embed their source revision, kind and game build. Probe executables remain diagnostic and cannot pass the public package gate.

## Other existing toolchains

On ARM64 Linux, or with another prepared cross sysroot, select the compiler and library locations explicitly:

```sh
make -C dm/linux CC=aarch64-linux-gnu-gcc GAME_BUILD=94012   CPPFLAGS=-I/path/to/Vulkan-Headers/include   SDL2_LIBS=/path/to/sysroot/lib/libSDL2.so ZLIB_LIBS=/path/to/sysroot/lib/libz.so   OUT=/path/to/build /path/to/build/d2r-linux-novideo
```

Use `CC=cc` only on a suitable ARM64 Linux host. Direct ABI requirements and the target's transitive SDL/Vulkan/driver dependencies still need checking; a successful link does not prove compatibility.

## Checks

Use Python 3.9–3.12 with the pinned preparation dependencies. A task-local environment keeps these separate from system packages:

```sh
python3 -m venv .scratch/checks/python
.scratch/checks/python/bin/python -m pip install --only-binary=:all: -r dm/linux/requirements-prepare.txt
.scratch/checks/python/bin/python -B -m unittest discover -s dm/linux/tests -p 'test_*.py'
```

Optional ARM64 instruction-emulation cases skip when Unicorn is unavailable. They use synthetic instructions and do not require game files.

### BC texture regressions

Test discovery runs [the CPU regression](tests/test_compressed_update.py) with a local C compiler and UBSan.
For an additional AddressSanitizer pass from `dm/linux`, use a temporary output directory. The CPU fixture covers
all 16 formats, short and padded pitches, edge blocks, sparse updates, BC6H
half-float endpoints and every BC7 mode. Check both defaults for plain char.

```sh
out=$(mktemp -d)
for sign in signed unsigned; do
    cc -std=gnu11 -O1 -g -f"$sign"-char -fsanitize=address,undefined -fno-sanitize-recover=all \
        tests/compressed_update.c ../gfx/tex/nvn_bcdec.c -lm -o "$out/compressed-update"
    "$out/compressed-update" || exit 1
done
```

On a Linux host with SDL2, zlib and Vulkan headers, run
`make check-native-bc OUT="$out" CPPFLAGS="-I$D2R_VULKAN_HEADERS"`.
This uses synthetic Vulkan dispatch for 94012. It checks each format and
limit, allocation failure cleanup, and the actual Tegra deswizzle and upload
bytes with CPU decoding and direct staging independently enabled. The
[portable inspector and optional shim tests](../../../../capability/linux/vulkan_bc/README.md)
cover device enumeration and vendor-specific behavior separately.
GPU sampling and presentation need device probes.

### Linux startup compatibility

Use `make check-clear-unorm OUT="$out"` with a native Linux compiler. On
AArch64 glibc this compares the explicitly selected compatibility symbol
against the toolchain's default `pow` at every unorm8 rounding boundary.
The thread handle fixture also distinguishes the process leader from worker
TIDs. Audit the final ARM64 executables with `crates/scripts/linux_abi.py`.
The comparison fixture deliberately imports both math symbols. Results for
the release executable cover its own imports only, not a device's ICD or WSI.

### Memory fixtures

The native CPU fixtures `anonymous-physical-memory-probe`, `file-backed-physical-memory-probe`
and `linux-heap-reclaim-probe` exercise production memory SVCs with synthetic pages.
They check query boundaries, permissions, overlapping requests, rollback and actual
residency/zero-fill. The file-backed fixture also accepts `--defer`, `--pools` and
`--pools --reserve-edge`; use a temporary Linux filesystem supporting hole punching and
at least the runtime's existing 128 MiB reserve (`DM_TEST_BACKING_ROOT` selects it).
Heap reclamation is limited to private anonymous tails; shared/DMA-backed tails
are rejected without discarding their storage. These fixtures need no GPU or game.
The anonymous fixture also covers SDK thread stacks allocated by the host outside
the guest reservation: complete private anonymous RW spans are valid sources,
while read-only, borrowed and retired guest stack spans remain invalid. This
distinction is required by the existing `hle_guestthread.c` allocation path.

```sh
python3 dm/linux/package_runtime.py --build-dir /path/to/build --out /path/to/new-runtime.zip --with-preparer
```

Packaging statically validates a complete ARM64 executable, its Release marker, kind, game tag and current source revision. It rejects a stale or diagnostic binary without executing it. Optional WSI libraries require separate provenance and target validation.

Synthetic Python tests use temporary fixtures. Hardware, original-game and driver acceptance are separate tasks. Do not start games or connect to devices for a source-only review.

The build also mounts `crates/capability/linux/proc_memory/` and
`crates/capability/linux/status_hud/` from the same checkout.
Make assembles the source-matched Rust-generated memory reader and compiles the
shared status HUD with the existing GNU compiler. The Release identity includes
both. A clean NX build needs neither Cargo nor a prebuilt archive.

Vulkan and GLES send the selected API, device name, presented-frame counter and
clock to the same HUD. Set `DM_LINUX_STATUS_HUD=1` in the session environment to
show FPS, backend, renderer and process RSS. Set
`DM_LINUX_STATUS_HUD_POSITION=bottom-center` when the game's own interface uses
the upper left. `DM_LINUX_STATUS_HUD_LOG=1` adds one sample per second to stderr.

## Title selection and acceptance

```mermaid
flowchart LR
    D["Makefile · GAME_BUILD"] --> DA["d2r/host_probe.c"]
    S["soulknight_ns/build.py · backend"] --> SA["soulknight_ns/host.c"]
    DA --> L["dm/host/loader.c · load_modules"]
    SA --> L
    L --> M["selected module-mapped hook"]
    DA --> DI["D2R SDK init and nnMain"]
    SA --> SI["verify three module IDs, initialize SDK and enter nnMain"]
    DI --> F["shared OS services and NVN"]
    SI --> F
    F --> G["Vulkan or GLES replay"]
    G --> W["Linux SDL window"]
```

| Stage | D2R | Soul Knight NS |
|---|---|---|
| Build and receipt | Main Makefile selects 90447 by default or explicit 94012 | `soulknight_ns/build.py` selects Vulkan or GLES and checks the embedded identity |
| Startup and services | [D2R adapter](d2r/README.md), original SDK and guest entry, build-matched owned content | [Soul Knight adapter](soulknight_ns/README.md), ordered main/subsdk0/sdk identities, SDK initialization, original nnMain, font and exit services |
| Display and gameplay | Adapter receives module mapping, notification polling, drawable extent and input events | Adapter selects native Unity resolution, SDL exit chord and save completion |

Both link the shared module loader in `dm/host`, Linux OS services, NVN backends
in `dm/gfx/nvn` and SDL window bindings. For another title, establish title and
module build IDs, module order, SDK initialization, entry ABI, required imports,
resource inventory and save root first. Add its adapter beside `d2r/` and
`soulknight_ns/`, register its source list and select the front end explicitly.
Check wrong-title and wrong-build inputs, preparer archive paths, Release
identity, then verify device startup, input, rendering, save and clean exit
through the owning Pack launcher.

Shared NVN replay still owns classic-resource residency branches alongside the
GPU cache and fence lifetime they govern. The upstream HLE files still contain
SDK-overload registration and platform-conditional SVC implementations. Keep
those ownership and ABI boundaries in view when extending the adapters.

The historical offline rewriter in `dm/tools/patch_nso.py` still carries
upstream build-specific rules and byte guards. Its exported preparer path,
upstream provenance and existing offline policy are preserved. The SDK audio
and HID overloads in `dm/host/hle_audio.c` and `hle_hid.c` use file-local
queue/event and input-latch functions, respectively. Linux SVC address
reservation and backing remain together under the mapping lock, with the
wide-alias layout selected by the title configuration.
