# Rust workspace

ARM64 Android compatibility runtime: Android / Linux / engine capabilities built as dynamic libraries, deployed by subset via `deploy-select.py`, orchestrated by `rudroid-host-core` behind thin CLI `rudroid`.

## Architecture & Contracts

- **Same-kit dynamic loading**: `cargo build --workspace` builds all 33 capability cdylibs + loader (`rudroid` / `rudroid-loader`). `deploy-select.py` copies the requested `lib<id>.so` subset (aliasing `reply_catalog` from `librudroid_android_reply_catalog.so`) and verifies Release markers, kit identity and GLIBC≤2.28 before writing. Every run kit needs exactly one `android_base` and one `Kind::EngineProfile`.
- **Kernel vs capabilities**: `rudroid-host-core` (`host/`) owns discovery, `HOST_API_VERSION = 7`, guest bring-up and EngineProfile orchestration. Capabilities never link each other; shared code lives in plain libraries (`common`, `common/host-config`, `reply_catalog/format`, `addon/after_unity_module`, `unity/common`, `unity/player_lifecycle`). Cross-plugin authoritative state lives in host-core and the shared VM.
- **Kit identity**: `common/build.rs` stamps a content-derived `runtime_build_id` into every member; the loader refuses mixed kits and non-production markers (keep `host/src/lib.rs` `TEST_BUILD_MARKERS` and `scripts/kit_markers.py` in sync).
- **Native safety & layout**: C/assembly compiles only via `native-build`. Business code has no `unsafe` (`#![forbid(unsafe_code)]`); `common/tests/unsafe_boundaries.rs` enforces that JNI slot reads go through `jni_env.rs` and Host API calls go through `HostApiV0` methods. Keep `src/` implementation-only, unit tests in `tests/unit/`, integration tests in `tests/*.rs`, and rebuild dlopen'd cdylibs through `test-support`.
- **Docker**: Use `bash crates/scripts/docker-rust.sh` (`test` outputs are isolated under `target/test/` so they never pollute production `target/release/`). Full commands: [BUILD-DOCKER.md](../BUILD-DOCKER.md).

## Contents

| Area | Path | Responsibility |
|------|------|----------------|
| Core | `common/`, `common/host-config/`, `common/vulkan-wsi-allocator/`, `host/`, `native-build/`, `test-support/` | ABI/HostApi/detour/JNI wrappers, TOML config, GBM allocator, host kernel, C/asm glue, test harness |
| Android capabilities | `capability/android/{elf_load,bionic,jni_vm,framework,assets,native_events,media_fallback,zlib,reply_catalog,addon/}` | Guest ELF/Bionic/JNI/Android facade, NDK bridges, fixed replies and SDK addons (`gms`, `play_core`, `levelplay`, `fmod`, `unity_burst`, `unity_helpers`, `xlua`) |
| Android media prototype | [capability/android/media/](capability/android/media/README.md) | Optional NDK buffer playback prototype, outside the Rust kit. The fallback remains a separate capability. |
| Linux capabilities | `capability/linux/{sdl_runtime,sdl_wayland,status_hud,android_asset_packs,log_stderr,proc_memory,evdev,joydev}` | SDL GLES/Vulkan/audio/input, shared scanout HUD, extracted packs, stderr sink, shared procfs/evdev/joydev |
| Unity & engines | `capability/unity/{common,player_lifecycle,profile_2021_3,profile_2022_3,profile_6,mono,il2cpp_hook,plugin_lua,memory_policy,gamepatch/}`, `capability/engine/native_activity/` | Shared lifecycle + dynamic `runtime_control`, modern version profiles, ARM64 Mono bridge, IL2CPP L1 rules (`il2cpp_patch`), opt-in sandboxed Lua 5.4 prototyping (`plugin_lua`, omitted from normal kits), optional memory policy, title patches, non-Unity EngineProfile proof |
| Projects | `project/{unity_loader,unity_loader_web,unity_tools,handheld_probe,nx_loader,wine_loader}/` | Unity thin CLI (`rudroid`), Unity Web Player Linux adapter, standalone offline Unity CLI (`unity_tools`, excluded workspace built via `docker-rust.sh unity-tools` so it never enters runtime kits or `runtime_build_id`), handheld probe, independent NX and Je-Wine projects |
| Build & deploy scripts | `scripts/{docker-rust.sh,kit-postbuild.sh,deploy-select.py,package-sdk-release.py,cache_io.py,kit_markers.py,linux_abi.py,wsi_bundle.py,vulkan-input.py,wayland-input.py,malisx2-input.py,rudroid-rust-gles.Dockerfile}` | Fixed Docker entry, optional Vulkan/Mali post-build, unified Release deploy/packaging+ABI gate, shared cache I/O/WSI helpers and Python tests (`scripts/test_*.py`) |
| Profiles & docs | `deploy/*.txt`, `docs/{SUPPORT,COMPATIBILITY,RUNTIME-AND-PERF,PORTING}.md` | Checked-in Deploy Selection member lists and technical boundaries |
