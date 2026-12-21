# 支持矩阵、能力与 ARM64 Mono

本页合并原验收范围、能力清单与原生 ARM64 Unity Mono 配置说明。构建与部署命令见 [BUILD-DOCKER](../../BUILD-DOCKER.md)，兼容与 ABI 边界见 [COMPATIBILITY](COMPATIBILITY.md)，配置与性能取舍见 [RUNTIME-AND-PERF](RUNTIME-AND-PERF.md)。

## 已验证设备与五标题短程路径

| 设备 | 已检查环境 | 主要限制 |
|---|---|---|
| MiniLoong Pocket One | RK3566 / Mali-G52 / ARM64 / ~4 GiB / LoongOS 1.4.0.36 / GLIBC 2.38 | 只覆盖已登记板型及所测游戏构建 |
| TrimUI | Allwinner A523 / Mali-G57 / ~1 GiB / Buildroot 2022.05 / GLIBC 2.33 / SDL 2.32.6 KMSDRM | 丝之歌、吸血鬼仍有大量换页、加载停顿及音频 underrun |

| 标题 | Unity 构建 | 已完成的短程路径 |
|---|---|---|
| 空洞骑士 | 2020.2.2f1 IL2CPP | 读档、移动与动作、保存返回标题、退出 |
| 黑神话像素版 | 2021.3.14f1c1 | 森林场景、移动与技能、返回标题、菜单退出 |
| 泰拉瑞亚 1.4.5.6 | 2021.3.56f2 | 中文、角色与世界加载、移动交互、保存离开及新进程重读 |
| 丝之歌 | 6000.0.58f1 | 语言恢复（`M2H_lastLanguage`）、读档、移动与动作、保存、菜单/快捷键退出；有界 GLES/Vulkan 对照 |
| 吸血鬼幸存者 1.14.111 | 6000.0.61f1 | 森林战斗、移动、升级、结束本局与菜单退出；有界 GLES/Vulkan 对照 |

**默认策略**：五标题新状态默认 **OpenGL ES、75% 渲染**。丝之歌与吸血鬼 1.14 在同时满足设备树匹配（TrimUI/`allwinner,a523`、Loong/`rockchip,rk3566-rk817-tablet`）、运行库/局部依赖齐全及原生 `--probe-vulkan` 预检通过后，可在高级页手动选择 Vulkan。TrimUI 使用局部 Wayland 客户端与私有 Weston；**仅 A523 丝之歌**强制私有 Weston 全尺寸合成（75% 渲染 960×540 → 送屏 1280×720）以规避缩小缓冲直接扫描条纹，并可选渲染线程/FMOD 混音线程分配。

**已知失败与未验证范围**：
- A523 丝之歌完整高特效 Vulkan 读档黑屏未通过；Weston 外部捕获曾触发断言；早期 RGA/内核 Oops 根因未定。
- 1 GiB 短程通过不保证全关卡稳定 30 FPS 或长期无泄漏；ARM32、R36S、其他固件与游戏均未验收。
- 已记录的双机日志策略库存 `rust-kit-6d16cf1140c86bcf` 仅描述对应产物，源码变更须重新构建并审计。

## 产物与能力清单

Je Loader 的唯一可执行产物名为 `jeloader`，配套目录为 `jeloader.runtime/`。能力部署为 `lib<id>.so`；`reply_catalog` 由 `deploy-select.py` 经别名从 `librudroid_android_reply_catalog.so` 部署为 `libreply_catalog.so`。每个运行子集恰好包含一个 `android_base` 与一个 `Kind::EngineProfile`；能力间不直接链接，跨插件权威状态归 `rudroid-host-core` 与共享 VM。

| 分层 | 能力 id / 路径 | 职责与边界 |
|---|---|---|
| Host 内核 | `rudroid-host-core` (`crates/host/`)、`rudroid-unity-loader` (`crates/project/unity_loader/`) | 发现、Host API v7、guest bring-up、EngineProfile 编排；非能力、不部署 |
| Android 基础 | `android_elf_load`、`android_bionic`、`android_jni_vm`、`android_base`、`android_assets`、`android_native_events`、`android_zlib`、`android_media_fallback`、`reply_catalog` | AArch64 ELF/RELR/APS2/libdl、版本化 Bionic、共享 JNI、Activity/偏好/路径、NDK Assets/Looper/zlib/media 失败返回、固定 JNI 回复。不含自动 DT_NEEDED、完整 TLS/JVM/视频解码/在线服务 |
| Android Addon | `sdk_google_gms`、`sdk_google_play_core`、`sdk_levelplay`、`sdk_fmod`、`sdk_unity_burst`、`sdk_unity_helpers`、`sdk_xlua` | 本地 Task/Review/失败桥、FMOD AudioTrack（OpenSL 明确失败）、Unity 后续原生模块加载 |
| Linux 宿主 | `platform_sdl_runtime`、`platform_android_asset_packs`、`platform_log_stderr` | SDL 窗口/EGL/GLES/可选 Vulkan/音频/手柄输入、已解出资产包叠加、可选日志槽位 |
| Engine / Unity | `unity_2021_3`、`unity_2022_3`、`unity_6`、`engine_native_activity`、`unity_mono`、`il2cpp_patch`、`plugin_lua`、`unity_memory_policy` | 现代 profile 共用 `player_lifecycle`（暴露 `rudroid.unity.runtime_control.v1` 动态 `target_fps`）；Unity Web Player 3.x 由独立项目 `crates/project/unity_loader_web/` 承接；`engine_native_activity` 为最小非 Unity 证明项；`il2cpp_patch` 核对完整签名，最多 6 参数、30 条 L1 原生规则（支持标量/引用/C# `enum` 及 1–4 通道 `f32` HFA 参数与返回值，支持字段名、`temp_override`、`string_fallback`、`set_hfa`）；`plugin_lua` 为可选 Lua 5.4 快速适配/调研能力（正常发布包不部署，纯 L1 规则初始化后释放 VM）；`unity_memory_policy` 默认五标题不部署 |
| 标题补丁 | `hollow_knight_viewport`、`silksong_unity6`、`terraria_android`、`vampire_survivors`、`soul_knight` | 仅按 package 与精确构建门控；`silksong_unity6` 含语言持久化、TouchManager 适配器、菜单退出与合并后的视口逻辑 |

原生伴随库限定已批准的两个 Steamworks/SDK-ticket basename 及别名，由固定游戏目录 `NOW|LOCAL` 加载并拒绝 symlink 逃逸。

## 原生 ARM64 Unity Mono

桌面 Mono 标题复用同一套 host / Android Player / SDL 路径，以 Linux ARM64 Mono JIT + PortMaster-Unity 桥（对外仍叫 `libil2cpp.so`）代替客体 IL2CPP。离线数据制备见 [tools/README](../../tools/README.md#桌面-unity-移植准备)，成员表见 [unity6-mono.txt](../deploy/unity6-mono.txt)。

**激活条件（缺一不可）**：
1. kit 部署可选 Runtime `unity_mono`（`libunity_mono.so`）；
2. Host Config 含完整 `[unity.mono]` 节；
3. 不与 `il2cpp_patch` 同 kit（仅部署 `unity_mono` 但无 `[unity.mono]` 时保持普通 IL2CPP 计划；有配置但缺能力时 `validate_config` 拒绝）。

```toml
[paths]
game_files = "/port/game"
android_package_code = "/port/data/Title.apk"
android_obb_dirs = ["/port/data"]

[package]
packageName = "com.example.title"
versionCode = 1

[unity.mono]
bridge = "/port/native/libil2cpp.so"
runtime = "/port/native/libmonobdwgc-2.0.so"
managed_dir = "/port/managed"
manifest = "/port/data/android_package.json"
unity_version = "6000.0.66f2"
# abi = "arm64-v8a"
# plugins_map = "/port/data/plugins.map"
# frame_pacing = "android" # android | desktop | observe
```

**关键约束与验收**：
- 路径字段使用绝对路径，清单的 package/version/unity/abi/`scripting=mono`/apk 必须一致；拒绝 `UA_MONO64_*` 环境覆盖；JIT 同目录需含 `libMonoPosixHelper.so`、`libmono-native.so`。
- P/Invoke 映射由 `plugins_map` 或清单旁 `plugins.map` 限定（`lib`/`guest`/`native`/`none`/`stub steam`），不开放任意宿主路径。
- `frame_pacing = "desktop"` 需核定 `display_refresh_hz`（24–360）。
- **已验收案例（KTC 2.4.3）**：Release kit `rust-kit-86087d2077f5505b` 在容器软件 GLES 与 MiniLoong 第一岛实机均完成加载 165 个程序集、PCM 输出、保存退出与重读（MiniLoong 480×360 → 960×720、2 Job Worker，三段 60s 均值 34.189 FPS、P95 37 ms）。核心 kit 保持 GLIBC≤2.28，外部桥/JIT 另按目标固件审计。
