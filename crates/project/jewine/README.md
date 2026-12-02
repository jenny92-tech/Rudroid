# Je-Wine

This independent Python and native project supplies the compatibility runtime for Launcher Pack’s Je-Wine. The public port identifier is `wine-loongos`. The assembled shell, SDL menu and separate game adapters live in Launcher Pack. The production layout remains `roms/windows/.winecellar`, with a Ports bridge, a separate data directory per title and private prefixes.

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

NX and Je-Wine packagers share a host-side check of the relative WSI descriptor, regular files and ARM64 little-endian ELF header. NX additionally checks its own bundle notices. Je-Wine pins both file hashes; its Wine driver and WSI cooperate to signal a session-specific compositor frame. The Unity/NX WSI build uses a different upstream revision, allocation policy and patches. Wine owns the game Wayland surface. The SDL menu hands input and display ownership back before or during launch and has no borrowed game surface to pass to the shared SDL2 window query.

A Wine device definition matches architecture, firmware, compatible string and required paths. Its environment supplies host paths, audio/display choices and graphics providers. NX offline 2/4 GiB presets and Unity runtime settings have different inputs and lifetimes. Wine game adapters declare requested APIs, screen options and keyboard actions. The runtime retains its mapped-input fallback, per-device audio environment and explicit rejection of unsupported graphics or firmware.
