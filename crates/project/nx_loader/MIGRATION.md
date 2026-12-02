# nxloader migration verification · 2026-12-02

Rudroid base `07ed8908250376ca5bce5ab4e57122c79c6a578e`. The local review branch is `migration/nxload`. The imported public snapshot, public follow-up and local candidates are separate commits, followed by project routing and build changes. The [origin record](SOURCE-ORIGINS.md) identifies the source commits and license boundaries. The original checkout remains at the public tip with its nine tracked edits and five untracked source/fixture files.

The local original iOS ref was `9393b00ea9aca52d9254214da93738f26582562f`, and the shallow Android fork baseline was `3cfb9e806e1ba45428e816b84112cf099f900f8b`. The separate `d250eb9` snapshot is outside the published ancestry. At audit time GitHub main for jhaizhou-ops/d2r-mobile was `8e6ffa71c58842caacfed638fd79e9c569d84581` (latest listed release v2.3.6), and dodola/d2r-mobile was `69b1b09fb057c2bc68dbceeffbc4646a57dd68a5` (no listed GitHub releases). The NX Linux origin HEAD and local tracking ref agreed at `185ec91`. The import used only the selected published source paths and explicitly named local candidates. Git blobs preserve the original MIT license, vendor notices and source attribution.

## Build and host checks

The independent [Make build](dm/linux/BUILD.md) used the installed linux/amd64 bogo-builder:dev image `sha256:f539f5cddea8a2fca41644cc981a0bcf6abb3a968ffdf943f568bbc2fed72984`, existing Vulkan headers, read-only source and fresh outputs with 2 CPUs / 4 GiB. Both D2R builds used the same Make targets (`--runtimes` for 94012, separate OUT for 90447). Soul Knight used its build.py entry for each backend. The 94012 Vulkan novideo runtime passed the source-matched release gate and packaging with 443 allowlisted runtime/preparer files. Both D2R novideo production identities matched. The experimental GLES artifacts keep distinct identities.

| Title / build | Runtime | ELF SHA-256 |
|---|---|---|
| D2R 94012 | `d2r-linux` | `414125d2960e7c4c82e2c456fbad5d18efe011bea1a7a1cb3bc96d5282f64016` |
| D2R 94012 | `d2r-linux-gles-novideo` | `373e27c2632d957b0747ebdd7e984b0d5037ac50ca5bbe89abd47087a1fba7f0` |
| D2R 94012 | `d2r-linux-novideo` | `abd4d05e9bca260668cf81e995499dbf124f84ee611144de1b7c0e07d7b1d021` |
| D2R 90447 | `d2r-linux` | `2ab42111e71e9dd4478c8da494f334ef6c63005eb1de76d3175643bc3b7c8518` |
| D2R 90447 | `d2r-linux-gles-novideo` | `5d79463968312b8df68b53f475b807183b205b0931018a9a3a5a58693abe6c89` |
| D2R 90447 | `d2r-linux-novideo` | `cb8883ca21ff80476bf63c270ea2fc1799fd5d75a5eebf03ee6d4659e9ae39e2` |
| Soul Knight NS 1.2.0 | `soulknight-ns` | `356e95095568877996dd1c556c0a4047db332e4227d1c2e0d7ee64ced36375de` |
| Soul Knight NS 1.2.0 | `soulknight-ns-gles` | `744b461146f9063ce0d1e0eb58d0fcf68635e5961fd509d225142cc92a1ba3cd` |

D2R embedded source revision `b164b7477ff212b7e88645bc67ab5806a4d2555f236f64fbb5412e4a11b2dda3`. Soul Knight embedded source revision `76e13b059517ceed817678dae92ea3061a3646d69c2bc295ffb51f21bc4c2363`.

- The synthetic Linux Python suite passed 301 tests using the existing preparation environment and astcenc. The separate Soul Knight identity suite passed 7.
- Launcher Pack's current working tree passed all 9 D2R package tests and all 37 Soul Knight export/menu/launch tests. The latter initially lacked its macOS test helper at the expected target path. The helper was built from that Pack checkout with Cargo locked and offline into an isolated target directory, and supplied to the fixture at its HOST_HELPER binding. The on-device integration below used Pack's ordinary Release helper.
- Use the nxloader directory as the implementation root for Launcher Pack's Soul Knight package.py `--implementation` option. Existing player-facing filenames, title IDs, profile paths and install schemas continue to belong to their original launchers.

## MiniLoong RK3566 / 4 GiB

LoongOS 1.4.0.52, Linux 5.10.209, Mali-G52 g13p0, system Wayland, 960×720. All newly built programs and fixture state ran in temporary device directories. The installed runtime, game data, launch scripts and player profiles were left in place.

| Check | Result |
|---|---|
| D2R 94012 entry | The installed 2G entry passed its file check. The current Pack entry also passed with the migrated Vulkan novideo ELF, relocated launcher support, and paths imported from that installation. |
| Soul Knight NS entry | Pack's current finalize_native assembled a software-only preflight fixture with both migrated ELFs, the verified WSI library/descriptor and the normal Release helper. Its visible menu bridge passed `--check` on-device. The separately installed copy fails direct ADB execution of its helper on the ROM mount. With that same helper in an executable temporary directory, its manifest rejects the installed launcher.sh hash. The existing installation was left untouched. |
| Display | D2R 94012 Vulkan novideo (per-process Wayland WSI), D2R 94012 GLES novideo and Soul Knight GLES each presented one synthetic frame. Soul Knight's production Vulkan ELF exposes only its game entry and was checked for build identity and launcher integration. |
| Native CPU fixtures | Filesystem rename boundaries, thread handle queries, anonymous physical memory, heap reclamation and file-backed physical memory passed. The file-backed variants included deferred release, private pools and the reserve edge with pools enabled. |
| GPU fixtures | Compressed upload passed 351 checks and texture lifetime passed 2,067. Uniform snapshot passed with both settings, including actual fence ownership, overlapping data, GPU writes and final readback. |

Hardware observations here cover preflight and synthetic CPU/GPU execution. Gameplay, firmware menu interaction, audio, progress/save round trips, real-input offline preparation and TrimUI/A523 gameplay were not revalidated. Historical title observations retain their original device and build scope. No production kit or private game package was installed or published.

## Directory rename verification

After the rename to `nxloader/`, the D2R 94012 build and both Soul Knight backends were rebuilt through their documented entries. All five ELF hashes matched the table above. The D2R runtime/preparer package passed verification of all 443 file hashes against its manifest. Launcher Pack's Soul Knight private package entry accepted both runtimes from the renamed implementation root and rejected an intentionally incomplete shader bank. No private installation was assembled. The Linux suite (301 tests), Soul Knight identity suite (7) and Launcher Pack D2R package suite (9) passed. The device checks above predate the rename.

## Project directory and shared SDL window query · 2026-12-03

From `crates/project/nxloader/`, the existing Make entries rebuilt three D2R ELFs apiece for 94012 and 90447 and both Soul Knight NS ELFs. Both D2R novideo production gates passed at source revision `de0e536163447cdb64cbfbf4ab859dc2dc40b51274e8a025b250c334a3497683`. The Soul Knight receipts identify `bbbe445d0efa17392da13289d84c34a69806081f0a9c2bad8d4caf31f85912ac`. The Unity Release Vulkan kit was scanned as `rust-kit-66eece50393036cf`, including the common window query in its identity. A 19-member Silksong selection passed subset verification and the direct glibc 2.28 audit. After the CLI tests, a fresh quiet Release build verified all 33 kit members against the original manifest.

| Capability | Runtime boundary |
|---|---|
| Wayland and Vulkan | Both loaders call the [same SDL window query](dm/linux/WSI.md) and can consume Rudroid's optional WSI layer. Unity translates Android surface creation in `sdl_runtime/src/vulkan.rs`. NX uses `window_vulkan.c` and NVN replay. NX's explicit private mode pins a library selected by directory and snapshots drawable size on the window thread. Unity accepts a launcher-supplied library and optional layer name, with a pinned process-wide query for pixel size. |
| GLES | NX `window_gles.c` creates an ES 3.2 context and detaches it for the NVN worker. Unity's SDL capability owns guest EGL binding, swap and render scaling. Neither requires the Wayland query for GLES. |
| Input and audio | NX `front_sdl.c` maps polling to Horizon HID button bits and logical touch coordinates. Unity dispatches hotplug and calibrated input through Android/JNI. NX `audio_sdl.c` drives AudioOut callbacks and adjusts channel count with SDL_AudioCVT. Unity's `real_audio.rs` accepts queued PCM with bounded producer waits. |
| Profiles and build | NX `device_profiles.py` selects offline install paths and resources. Unity host config feeds live Android/engine capabilities. NX Make and Unity Cargo continue to use their respective compiler images. Both compile the MIT unit without sharing intermediate objects. Title build IDs, NS services, NVN translation and Unity-specific patches stay with the relevant guest ABI. |

The Linux synthetic suite passed 301 tests, Soul Knight identity passed 7, and Launcher Pack passed 9 D2R and 37 Soul Knight tests. D2R runtime and preparer packaging passed all 443 size and SHA-256 checks. Soul Knight package.py accepted both source-matched ELFs from the nested implementation root and rejected an incomplete synthetic shader bank. The Unity common, kit identity, unsafe budget and SDL tests passed, including X11 rejection of the Wayland query followed by a fresh GLES session. The CLI also rejected an invalid SDL driver without starting a guest. Six hardware-only Rust tests were ignored by the host suite.

Isolated MiniLoong RK3566 tests on LoongOS 1.4.0.52 used the installed compositor and an executable temporary directory. D2R 94012 Vulkan novideo presented one synthetic frame via the private WSI. D2R 94012 GLES novideo and Soul Knight GLES each presented one frame. Unity reported its GLES/Vulkan features and passed private Vulkan preflight with zero guest frames. Without the private WSI, both D2R and Unity rejected the firmware ICD's missing Wayland surface extension. Explicit GLES remained usable. Both freshly assembled Pack menu entries passed on-device file preflight using the rebuilt runtimes. Soul Knight's production Vulkan entry only accepts a native game directory, so its game-frame path was not exercised. Gameplay, save round trips, a complete private Soul Knight package, and TrimUI/A523 remain outside this run.

## Local main and the Linux capability · 2026-12-03

The daily Rudroid checkout fast-forwarded from `07ed890`. Use [the NX build guide](dm/linux/BUILD.md) from this checkout. `adc7c45` placed the project at `crates/project/nx_loader`. `3137a88` moved the MIT C and header byte-for-byte to [sdl_wayland](../../capability/linux/sdl_wayland/AGENTS.md). The Unity Vulkan capability compiles them through native-build. The D2R and Soul Knight Vulkan Make targets compile them through the NX source list. Both NX identity fixtures check sensitivity to a change to the shared files (`c2a439a`).

From the main checkout with fresh NX output, `dm/linux/build.sh --runtimes` built the three Release variants per game build (94012 and 90447) with the fixed builder and headers from Rudroid’s own native-input cache. Both `dm/linux/soulknight_ns/build.py` backends built. The D2R runtime/preparer ZIP with optional WSI verified all 454 member hashes and sizes; the 90447 software-only ZIP verified all 16. The 94012 Vulkan novideo ELF SHA-256 was `7a34ebde9b1cb0f73a310200c248982e0e4718a263c294607775a7c69d346630`. The main-checkout synthetic NX suite ran 301 tests, 284 passed and 17 optional cases skipped in the isolated preparation environment. The Soul Knight identity suite passed all 7. The Pack working tree passed 9 D2R and 37 Soul Knight tests.

Unity’s fixed Docker Vulkan Release test entry passed 178 common, kit-identity and SDL tests; 6 were ignored. The Xvfb session test exercised the non-Wayland query failure and subsequent GLES startup. A final quiet production build passed kit identity and glibc 2.28 checks for all 33 members of `rust-kit-5a39b7ee3759d5d9`; 19 Silksong deployment members including the CLI verified against that manifest.

In a fresh temporary directory on MiniLoong RK3566 / 4 GiB, LoongOS 1.4.0.52, Mali-G52 g13p0, `--display-probe` presented one synthetic frame each with D2R 94012 Vulkan novideo + private WSI, D2R 94012 GLES novideo and Soul Knight GLES. The drawable was 960×720. The Unity CLI’s `--probe-vulkan` succeeded with the private layer and reported zero guest frames. Without the layer both Vulkan entries rejected the firmware ICD’s missing Wayland surface extension; an absent Wayland display also failed Unity preflight. Real title gameplay, saves, audio, 90447 device rendering, Soul Knight Vulkan gameplay and TrimUI/A523 remain outside this run.
