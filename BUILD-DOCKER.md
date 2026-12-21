# Rudroid Docker Build, Test & Deploy

开发边界与已知坑见 [DEVELOPMENT.md](DEVELOPMENT.md)，移植流程见 [PORTING.md](crates/docs/PORTING.md)，支持范围见 [SUPPORT.md](crates/docs/SUPPORT.md)。

## 构建与定向测试

所有 Rust 构建/测试仅通过 `crates/scripts/docker-rust.sh` 在本地固定镜像 `rudroid-rust-gles:20260917`（`linux/arm64`）中运行，不会拉取或自动重建镜像。

```sh
bash crates/scripts/docker-rust.sh build --release --sdl
bash crates/scripts/docker-rust.sh test --release --sdl
bash crates/scripts/docker-rust.sh test --release --sdl -- -p rudroid-unity-loader -p rudroid-linux-sdl-runtime
bash crates/scripts/docker-rust.sh check --release -- -p rudroid-common
```

- `--` 之后的参数原样透传给 Cargo（仅用于收窄 `check`/`test`；`build` 始终编全量 kit）。
- **测试隔离**：`test` 自动输出到 `crates/target/docker-linux-arm64/target/test/`，不会污染生产 `target/release/`。
- **可选开关**：`--debug`（私有诊断构建）、`--diag-probes`（私有几何/Wayland/帧捕获探针，配合 `RUDROID_DIAGNOSTICS=1`；生产包勿加）、`--vulkan`（附加 WSI 构建）、`--portable-wayland`（附加私有 SDL 2.32.6 + 通用 Vulkan loader，最低 GLIBC 2.29）、`--malisx2 [--driver-only]`（离线构建独立 Linux Mali ICD，单独按 GLIBC≤2.33 审计，经 `scripts/kit-postbuild.sh` 执行）。
- **其他固定动作**：
  - `bash crates/scripts/docker-rust.sh evdev`：产出共享 Rust evdev C ABI（Je-Wine 与 Handheld Probe 共用）。
  - `bash crates/scripts/docker-rust.sh proc-memory-asm`：重生成并自动同步 `crates/capability/linux/proc_memory/nx_meminfo.S`（NX 纯 Make 绑定）。
  - `bash crates/scripts/docker-rust.sh handheld-memory`：构建 Handheld Probe 可选内存采集器。
  - `bash crates/scripts/docker-rust.sh unity-tools`：在独立 `target/unity-tools/` 目录离线测试并构建 `crates/project/unity_tools/`（`rudroid-unity-tools`，用户侧免解释器，`GLIBC ≤ 2.28`，不混入游戏运行时 kit）。

### 固定容器约束

- 容器使用 `--init --rm --pull=never --read-only --tmpfs /tmp:rw,exec,size=1g --memory=4g`，默认 4 CPU（可设 `RUDROID_DOCKER_CPUS` 调整），容器名带 PID 后缀避免无意义排队死等。
- 源码只读挂载，构建期间禁止修改源码、manifest 或 `Cargo.lock`。缓存固定在 `crates/target/docker-linux-arm64/{target,cargo}`，Mesa shader cache 复用 `target/mesa-shader-cache/`（32M 上限）。
- 首次准备镜像（需维护者授权）：

```sh
docker build --platform linux/arm64 \
  -f crates/scripts/rudroid-rust-gles.Dockerfile \
  -t rudroid-rust-gles:20260917 .
```

- C/汇编边界统一经 `crates/native-build` 使用镜像内置 `gcc`/`ar` 编译（release `-O2`，其他 `-O0`），忽略外部 `CC`/`CFLAGS`。

### 专项与本地真游戏回归

- **Python 脚本/工具回归**：

```sh
python3 -B -m unittest discover -s crates/scripts -p 'test_*.py'
.venv-unity/bin/python -m unittest discover -s tools/tests
.venv-unity/bin/python -m unittest discover -s tools/unity_astc/tests
```

- **WSI 故障边界回归**：

```sh
bash crates/scripts/docker-rust.sh test --release -- -p rudroid-vulkan-wsi-allocator -p rudroid-native-build
bash crates/scripts/docker-rust.sh test --release --vulkan -- \
  -p rudroid-native-build -p rudroid-linux-sdl-runtime \
  wsi_contract_rejects_null_dispatch_and_keeps_release_errors -- --ignored
```

- **本地真游戏启动测试（需提供只读 Vampire Survivors 1.14 目录）**：

```sh
RUDROID_VAMPIRE_GAME_DIR=/absolute/path/to/gamedata \
  bash crates/scripts/docker-rust.sh test --release --sdl -- \
  -p rudroid-unity-loader --test real_game_startup \
  real_vampire_survivors_standard_memory_chain -- \
  --exact --ignored --nocapture --test-threads=1
```

## 生产发布顺序（单步审计部署）

正式交付必须来自纯 Release 构建（无 `--debug` / `--diag-probes`）。`deploy-select.py` 一站式完成 **Release 正向标记与非生产符号检查、同 kit `runtime_build_id` 一致性校验、静态 ARM64/GLIBC 上限审计、白名单子集原子拷贝**，并在目标目录写出包含 `kit_id`、成员 SHA256 与 Linux ABI 摘要的 `.deploy-select-manifest.json`（可选 `--abi-report` 另存独立 JSON）：

```sh
bash crates/scripts/docker-rust.sh build --release --sdl

python3 crates/scripts/deploy-select.py \
  --build crates/target/docker-linux-arm64/target/release \
  --dest crates/target/docker-linux-arm64/target/deploy-silksong \
  --from-profile crates/deploy/silksong.txt \
  --include-loader --max-glibc 2.28 \
  --abi-report crates/target/docker-linux-arm64/target/deploy-silksong/linux-abi.json
```

- 所有 Linux 成员（含 loader）各自必须带有唯一、全套一致的 kit ID。可用已部署目录作为 `--build` 再选子集，原清单必须完整。组包时用 `--expect-manifest` 指向已验收的 `.deploy-select-manifest.json`，按部署名复核所选成员的身份、字节和 ABI。只有 ID 的旧清单不能证明文件内容。
- 需要单独检查目标设备上的外部依赖（如系统 `libSDL2`）时，可直接调用 `python3 crates/scripts/linux_abi.py --file /path/to/libSDL2-2.0.so.0 --max-glibc 2.28`。
- 编译与部署均使用 `jeloader`，与 `jeloader.runtime/` 同级安装；`reply_catalog` 已由 `deploy-select.py` 自动重命名为 `libreply_catalog.so`。
- 统一全量 Release（含全套运行库 + 可选 `libplugin_lua.so` + 独立 `bin/rudroid-unity-tools` + `tools/rudroid_sdk.py` + `sdk/`）由 `python3 crates/scripts/package-sdk-release.py --build crates/target/docker-linux-arm64/target/release --unity-tools crates/target/docker-linux-arm64/target/unity-tools/release/rudroid-unity-tools --out ./release-out` 生成（版本号 `v<YYYYMMDD>-<前6位kit哈希>`），并由 [.github/workflows/release-sdk.yml](.github/workflows/release-sdk.yml) 在原生 ARM64 Runner 上执行相同门禁后发布 GitHub Release；单个游戏默认选配（`stage` / `deploy-select.py`）默认不带 Lua 插件，需要调试或脚本适配时按需加入。
- 禁止向正在运行 loader 的目录覆盖部署；对外二进制归档须附带根 `LICENSE`、`NOTICE`、`THIRD-PARTY-NOTICES`、可选 WSI/ICD 许可目录及对应源码地址，校验信息统一记入 `dist/ARTIFACTS.json`。
