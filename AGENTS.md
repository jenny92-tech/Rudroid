# Rudroid

Handheld porting toolkit with a Rust runtime for ARM64 Android Unity libraries (IL2CPP and prepared ARM64 Mono) on ARM64 Linux, plus independent `unity_tools` (offline Rust Unity CLI), `nx_loader` (Switch/Make), `wine_loader` (Box64/Wine) and `handheld_probe` projects.

## Hard Guardrails

- **Build & test entry**: Rust build/check/test uses ONLY `bash crates/scripts/docker-rust.sh` with the existing local image `rudroid-rust-gles:20260917` (4 GiB memory, existing caches). Never install ad hoc toolchains, pull/create extra Docker images, or run global `docker prune`. Never edit workspace sources, manifests, or `Cargo.lock` while a Docker build/test is running.
- **Production release gate**: Ship Release-only kits via `crates/scripts/deploy-select.py` (verifies `rudroid_release_build_marker`, rejects Debug/test/diag markers, checks same-kit `runtime_build_id` and ARM64 GLIBC≤2.28 ceiling). Normal runs emit errors only (`RUDROID_DIAGNOSTICS=1` for diagnostics).
- **Private inputs & licenses**: Games, saves, keys, caches and device captures are local ignored inputs—never commit or copy them into public packages/docs. First-party code uses root [LICENSE](LICENSE) (noncommercial source-sharing); preserve third-party licenses and [NOTICE](NOTICE) / [THIRD-PARTY-NOTICES](THIRD-PARTY-NOTICES).
- **No system tampering**: Keep overrides/shims inside game directories; never replace system `libc`, GPU drivers, or firmware boot files. Do not empty system Trash automatically.
- **Native safety**: Business code uses safe wrappers in `crates/common` and `crates/capability/unity/common`; keep `#![forbid(unsafe_code)]` on safe modules and verified ABI/ownership contracts on unsafe boundaries.

## 公共组件复用优先

- 动手前先按职责跨仓库查找已有实现、调用方和测试。查到组件后确认实际调用链，不能只凭名称判断能力缺失。
- 能直接复用就调用已有接口。能力不足时优先扩展原组件并补回归测试。只有确认没有合适实现，或原组件确实无法扩展时，才新增组件，并说明查过哪些实现及不能复用的具体原因。
- 按职责归属放置代码。跨引擎能力放在对应公共层，引擎层只处理引擎差异，游戏层只保留该游戏的配置和特例。禁止在单个游戏或插件里复制公共逻辑，也不要另建功能重叠的公共模块。
- 验收时检查重复实现，验证原有调用方和新增调用方，说明哪些已接入、哪些仅可复用、哪些尚未验证。单个游戏跑通不能替代公共层回归。

## Navigation

| Path | Responsibility |
|------|----------------|
| [README.md](README.md) | Project overview, documentation index and entry commands |
| [BUILD-DOCKER.md](BUILD-DOCKER.md) | Fixed Docker build/test entry and single-step Release deployment |
| [DEVELOPMENT.md](DEVELOPMENT.md) | Module boundaries, memory/lifecycle review, core terms and known pitfalls |
| [crates/AGENTS.md](crates/AGENTS.md) | Rust workspace architecture, capability layout and scripts |
| [crates/project/nx_loader/AGENTS.md](crates/project/nx_loader/AGENTS.md) | Independent NS Make runtime and offline preparation |
| [crates/project/wine_loader/AGENTS.md](crates/project/wine_loader/AGENTS.md) | Independent Box64/Wine runtime and component builders |
| [crates/capability/android/media/README.md](crates/capability/android/media/README.md) | Android NDK playback prototype and decoder tests, outside the Release kit |
| [crates/project/unity_tools/README.md](crates/project/unity_tools/README.md) | Standalone Rust offline Unity CLI (`rudroid-unity-tools`: APK/XAPK/PAD, IL2CPP metadata inspect, static plugin check) |
| [crates/project/handheld_probe/README.md](crates/project/handheld_probe/README.md) | Handheld input, capture and read-only diagnostics probe |
| [sdk/README.md](sdk/README.md) | Rapid-adaptation SDK (L1 rules, optional Lua 5.4 prototyping, type declarations, examples) |
| [tools/README.md](tools/README.md) | Host-side Python tools: offline Unity ASTC prep (`unity_assets.py`), desktop Mono prep (`unity_port.py`), Legacy Unity Web (`legacy_unity/`), and SDK wrapper (`rudroid_sdk.py`, delegates to `rudroid-unity-tools` when runnable) |
| `dist/ARTIFACTS.json` | Single checksum inventory for accepted release archives |
