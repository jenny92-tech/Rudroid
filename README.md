# Rudroid

Rudroid runs ARM64 Android Unity native libraries on ARM64 Linux through a thin
Rust loader and optional capabilities for ELF, Bionic, JNI, graphics, audio and input.
For a desktop Mono game, use the [offline tools](tools/README.md#桌面-unity-移植准备)
to check and prepare its files, then launch `rudroid <config.toml>` with `unity_mono` enabled ([support & Mono config](crates/docs/SUPPORT.md#原生-arm64-unity-mono)).

The [Android NDK media prototype](crates/capability/android/media/README.md) provides optional local H.264/AAC playback.

Sibling projects in this repository:
- [Unity Tools](crates/project/unity_tools/README.md): standalone Rust CLI (`rudroid-unity-tools`, no user runtime interpreter required) for atomic CRC-verified APK/XAPK extraction, IL2CPP metadata analysis and static plugin checks (built independently from runtime kits).
- [Handheld Probe](crates/project/handheld_probe/README.md): input automation, screen capture/recording and read-only device diagnostics.
- [Je-Wine](crates/project/wine_loader/README.md): Box64/Wine compatibility runtime and component builders.
- [nx_loader](crates/project/nx_loader/README.zh-CN.md): independent ARM64 Linux NS runtime (Make build, [own license](crates/project/nx_loader/LICENSE)).

Bogodroid is the separate [knowledge base](https://github.com/jenny92-tech/Bogodroid); historical C++ behavior references remain in its Git history rather than a sibling source tree.

## Current status

Five titles have bounded gameplay, input, audio, save and exit checks on
MiniLoong (RK3566 / Mali-G52 / ~4 GiB) and TrimUI (Allwinner A523 / Mali-G57 / ~1 GiB):
Hollow Knight, HSH pixel edition, Terraria, Silksong and Vampire Survivors.
All five launchers default to OpenGL ES and 75% rendering; Vulkan is manually selectable for Silksong and Vampire Survivors after native preflight (`--probe-vulkan`). ARM32 and R36S remain unverified. Full details live in [SUPPORT.md](crates/docs/SUPPORT.md).

## Documentation & Entry Points

| Topic | Document |
|---|---|
| Build, test and single-step Release deploy | [BUILD-DOCKER.md](BUILD-DOCKER.md) |
| Development boundaries, core terms and known pitfalls | [DEVELOPMENT.md](DEVELOPMENT.md) |
| Workspace layout, capabilities and scripts | [crates/AGENTS.md](crates/AGENTS.md) |
| Supported devices/titles, capability list & ARM64 Mono | [crates/docs/SUPPORT.md](crates/docs/SUPPORT.md) |
| Linux ABI, Bionic coverage, EngineProfile contract & ABI evidence | [crates/docs/COMPATIBILITY.md](crates/docs/COMPATIBILITY.md) |
| Runtime configuration, graphics/thread policy & performance decisions | [crates/docs/RUNTIME-AND-PERF.md](crates/docs/RUNTIME-AND-PERF.md) |
| 4-milestone handheld porting guide | [crates/docs/PORTING.md](crates/docs/PORTING.md) |
| Offline Unity asset prep (`unity_assets.py`), desktop Mono prep (`unity_port.py`) & SDK CLI (`rudroid_sdk.py`) | [tools/README.md](tools/README.md) |
| Rapid adaptation SDK (L1 native rules, optional Lua 5.4 prototyping, zero-Docker Release kits) | [sdk/README.md](sdk/README.md) |
| External upstream references & adoption boundaries | [docs/REFERENCES.md](docs/REFERENCES.md) |

## Quick Commands

Run from this repository root using the existing fixed Docker environment:

```sh
bash crates/scripts/docker-rust.sh test --release --sdl
bash crates/scripts/docker-rust.sh build --release --sdl
python3 crates/scripts/deploy-select.py \
  --build crates/target/docker-linux-arm64/target/release \
  --dest crates/target/docker-linux-arm64/target/deploy-silksong \
  --from-profile crates/deploy/silksong.txt --include-loader --max-glibc 2.28
```

## Acknowledgements & License

Thanks to binarycounter and the [Bogodroid](https://github.com/binarycounter/Bogodroid) contributors.

First-party code uses the [Rudroid Noncommercial Source-Share License 1.0](LICENSE) (noncommercial use only; distribution or network access requires public corresponding source under the same license). Third-party components retain their original licenses; see [NOTICE](NOTICE), [crates/AUTHORS](crates/AUTHORS), [THIRD-PARTY-NOTICES](THIRD-PARTY-NOTICES) and [CONTRIBUTING](CONTRIBUTING).
