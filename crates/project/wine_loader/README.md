# Je-Wine

This independent Python and native project supplies the compatibility runtime for Launcher Pack’s Je-Wine. The public port identifier is `wine-loongos`. The assembled shell, SDL menu and separate game adapters live in Launcher Pack. The production layout remains `roms/windows/.winecellar`, with a Ports bridge, a separate data directory per title and private prefixes.

The private ext4 receipt binds each verified archive to its extracted file digests, modes and exact symlink targets. Startup checks inode stamps and hashes changed files. Installation and repair verify content before reusing a component and before publishing a staged tree. Missing member evidence requires the verified component archive again. Keep the offline package available for repair. Player prefixes live outside the replaceable releases.

## Build from the Rudroid checkout

Python 3.10+ is required for host tools. Run from this directory:

```sh
python3 -m unittest discover -s tests
python3 src/scripts/build-runtime.py --wsi "$WSI_BUNDLE" --output "$COMPONENT_OUT"
python3 src/scripts/build-bootstrap.py --inputs "$BOOTSTRAP_INPUTS" --image "$SQUASHFS_IMAGE_ID" --output "$BOOTSTRAP_OUT"
python3 src/scripts/build-runtime.py --inputs "$COMPONENT_INPUTS" --output "$COMPONENT_OUT" --catalog "$COMPONENT_OUT/catalog.json" --offline-zip "$OFFLINE_ZIP"
```

The stand-alone `--wsi` build uses the same checks and archive writer as the full component builder. It emits a content-addressed tarball without updating the catalog. Set `WSI_BUNDLE` to the Wine WSI archive directory described below.

Both input files are JSON objects mapping names to explicit local paths. The bootstrap requires the six inputs in [bootstrap-sources.json](bootstrap-sources.json) and a local Docker image ID containing mksquashfs. The runtime requires box64, wine-close, wine-borderless, wine-source, wine-wayland, x86-source, xkb-source, sarek-source, wsi and a writable source-cache. Source archives, built binaries and patches have pinned hashes in [runtime-sources.json](runtime-sources.json). The wsi input is the verified Wine library/manifest pair, also archived in Launcher Pack’s `_kit/compat/vulkan-wsi-arm64-wayland`. Native component build details are in [the build record](src/runtime-patches/BUILD.md). Use fresh output and cache directories. Give the resulting bootstrap directory to Pack via `WINE_BOOTSTRAP_DIR`; install the offline component ZIP separately.

## Source and license

The source import copied 35 tracked files byte-for-byte from `jenny92-tech/portmaster-launcher-pack` commit `de6f7a063960309d2f77c0011b85c2986f66ada0`, under `ports/wine-loongos/`, preserving relative paths. The layer/installation unit tests came from that commit’s `tests/test_wine_loongos_layers.py`. Pack retains its existing uncommitted ZIP bytecode exclusion and isolated package fixtures as separate local commit `d992b6e`. The installed files, prefix, original inputs and private binaries are external to these source trees. Je-Wine retains CC BY-NC-SA 4.0 attribution; Wine, Box64, DXVK, WSI, CPython, fonts, input and preparation tools retain their upstream licenses. See [LICENSE](LICENSE), component and bootstrap records.

## Reuse boundaries

Unity, NX and Je-Wine packagers share a host-side check of the relative WSI descriptor, regular files and ARM64 little-endian ELF header. NX additionally checks its own bundle notices. Je-Wine pins both file hashes and checks the direct GNU ABI through Rudroid’s host-side ELF auditor at the pinned Wine layer’s GLIBC 2.30 ceiling; its Wine driver and WSI cooperate to signal a session-specific compositor frame. The Unity/NX WSI build uses a different upstream revision, allocation policy and patches. Wine owns the game Wayland surface. The SDL menu hands input and display ownership back before or during launch and has no borrowed game surface to pass to the shared SDL2 window query.

A Wine device definition matches architecture, firmware, compatible string and required paths. Its environment supplies host paths, audio/display choices and graphics providers. NX offline 2/4 GiB presets and Unity runtime settings have different inputs and lifetimes. Wine game adapters declare requested APIs, screen options and keyboard actions. The runtime retains its mapped-input fallback, per-device audio environment and explicit rejection of unsupported graphics or firmware.

## Migration verification · 2026-12-03

Rudroid local main `0a0e927` and Launcher Pack local main `00b4848` form the reviewed build pair. Pack’s `f167bc2` replaced its runtime source copies with exports of a full Rudroid commit. Its gameplay-independent smoke tests use a temporary inert bootstrap. The clean Pack source export built through `_kit/dist_port.sh wine-loongos`, the SD-card and Sunken Dragon adapter ZIP entries. All 92 Pack Wine tests and all 19 Rudroid Je-Wine tests passed. A missing pinned Git source failed before the existing staging directory was replaced.

From the public archived ELF and descriptor, `build-runtime.py --wsi` reproduced all fields of the component catalog entry: 132,547 compressed bytes and SHA-256 `d752cb930161e9f63eb07cab9edf133903d0b02d65ca95a5a7772f073b9c402f`. Git stores the ELF as 0644. The builder writes 0755 for the ELF and 0644 for the descriptor inside the tarball. The host Clang/LLD cross-link also produced both Win64 GUI helpers. Those local PE builds were compile checks only.

On a MiniLoong RK3566 / 4 GiB running LoongOS 1.4.0.52, the temporary SD-card layout ran its actual Ports bridge. A separate private mount namespace used the device’s existing bootstrap software image, verified by the original bootstrap code, with matching bootstrap provenance and temporary caches. Automatic device detection rejected the unregistered firmware before creating player state. With an explicit 1.4.0.36 test profile, the menu’s list entry discovered the installed Sunken Dragon adapter and reported five missing game files. This exercised the public shell, private interpreter, discovery and missing-data path. No Windows game was started or prefix installed. The local checkout supplied no complete pinned component inputs; the historical Wine driver builder image was absent. A complete Wine/Box64 offline pack, a fresh bootstrap build, gameplay and other handheld firmware were not validated.

Je-Wine ships the ARM64 `librd_evdev.so` next to the launcher. Build it with
`bash crates/scripts/docker-rust.sh evdev` from the Rudroid root. The session
snapshots sysfs before spawning the converter and matches its own uinput
description with pidfd_getfd and UI_GET_SYSNAME. Kernels and process permissions
must permit duplication of a direct child's descriptor.
