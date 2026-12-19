# Linux ABI、Bionic 与 EngineProfile 契约

本页合并 Linux 掌机兼容边界、Bionic API 范围、EngineProfile 接口契约及核心二进制/生命周期证据摘要。

## Linux 掌机 ABI 边界

Rudroid 生产目标是明确的用户态 ABI：**ELF64 LE AArch64 + GNU glibc**，核心 kit 直接 VERNEED 上限 **GLIBC 2.28**（含 weak `statx`，由 `deploy-select.py` 内置 `linux_abi.py` 静态审计；`--max-glibc 2.17` 仅检查不降级）。可选 Wayland 客户端包最低 GLIBC 2.29、Mali ICD 单独按 ≤2.33 审计，不放宽核心门禁。

| 层 | 当前处理 | 未支持 / 仍需目标验证 |
|---|---|---|
| CPU / 用户态 | ELF64 LE AArch64 GNU；不传 `target-cpu=native` | ARM32、musl；64 位芯片不等于固件有 64 位库 |
| GNU libc | 直接 VERNEED ≤ 2.28 | 2.17–2.27 固件不能直接沿用；传递依赖（SDL/EGL/GLES/libz/libgcc/驱动）须实机核验 |
| 内核 / 页大小 | 读 native page size，拒页级 W/X 冲突 | 16/64 KiB 页与老旧内核未实测 |
| SDL / EGL / GLES | SONAME `libSDL2-2.0.so.0`，ES 3.2→2.0，主窗口交换走 SDL | KMSDRM 需 SDL page flip；Docker Mesa 不代表硬件性能 |
| ELF / Bionic | 版本化导入、RELR/RELA/APS2、FILE/线程 facade、init/fini | 自动 DT_NEEDED、完整 TLS、任意路径 dlopen、Android TCB、process-shared 同步未实现 |
| Unity / 退出 | 共用 `player_lifecycle`，`nativeDone` 前停托管并等回调，音频 stop/join 后释放 | 成功 capability/guest/SDL 保持进程有效期 |

## Bionic API 测试边界

`android_bionic` 在 Linux ARM64 GNU 上回答 guest 的 `libc.so` / `libm.so` / `liblog.so` 导入，并非完整 Android 15 Bionic：
- 对照基准为 AOSP `android-15.0.0_r1` ARM64 API 35 导出表（`crates/capability/android/bionic/tests/fixtures/android-15/`）。
- 单元测试验证所有已实现导出匹配独立 AOSP 版本节点，且拒绝外来库名、私有/GNU/未知版本与半空查询（`liblog` 仅无版本查询；`libm` 的 `ldexp` 为兼容别名）。
- 已覆盖行为族：allocator/errno/FORTIFY、FILE/变参/64 位偏移（`legacy_libc`/`stdio_cost`）、pthread 同步与属性、locale/UTF-8、信号/网络/POSIX（`conformance`）、版本化 AArch64 C guest（`bionic_guest`）。
- 未实现或不可安全直转 GNU 的服务（如命名信号量、process-shared 同步、Android TCB、部分 `accept4`/`posix_spawn` 等）按缺失处理，禁止裸 `dlsym` 回退到宿主。

## EngineProfile 与 Host API v7 契约

`rudroid-host-core` 负责发现 → 阶段初始化 → `prepare` → guest 映射 → `bootstrap` → `run`；新增非 Unity 引擎实现一个 `Kind::EngineProfile` 动态库（最小零 Unity 证明项为 `engine_native_activity`），只依赖 `rudroid-common`，不链接 `rudroid-unity-common` / `player_lifecycle`。

| 回调 (`RudroidEngineProfile`) | 时机 | 契约 |
|---|---|---|
| `validate_config` | register-JNI 之后、`prepare` 之前 | 缺失/非法配置返回负值 fail-closed |
| `build_guest_plan` | 构建 guest 装载计划 | 经 `RudroidGuestPlanBuilder` 追加相对 `.so` 路径（拒绝对路径与 `.`/`..`） |
| `prepare` | guest 映射前 | 分配 session（HandleTable）、订阅模块事件；返回 null 即失败 |
| `bootstrap` | guest 映射后 | 接收 `native_library_dir`，非零失败 |
| `run` | `bootstrap` 后 | `0`=完整清理退出，`RUDROID_ENGINE_RUN_PROCESS_EXIT`=偏好已落盘直接 `_exit`，负值=失败 |

`HOST_API_VERSION = 7`（仅允许表尾追加并升版本；跨能力新状态优先使用命名服务）：
- `register_service_typed` / `query_service_typed`（首登胜出、进程固定、按 ABI 版本匹配；已有 `rudroid.host.config_toml.v1`、`rudroid.unity.mono.v1`、`rudroid.unity.runtime_control.v1`、`rudroid.elf.guest_libdl.v1`）。
- `config_array_size`（纯数组长度）、`config_set_string`（仅限 `package.mainIntentBundle.<key>` 首写胜出）、`register_file_overlay`（精确规范路径首登胜出，供 sealed `boot.config` 使用）。

## 关键 ABI 与生命周期实证摘要

以下为原生逆向与实机归因确立的门控依据（私密游戏二进制不入库）：

| 主题 | 精确构建 / SHA-256 证据 | 确立的边界与回归点 |
|---|---|---|
| Unity GC handle ABI（通用版本族与裁剪探测） | 历史实测覆盖 `2021.3.14f1c1` (`27bb8e23…`)、`2022.3.62f2` (`f8a4c527…`)、`6000.0.58f1`/`6000.0.61f1` | `il2cpp_abi.rs` 按 Unity 版本语义直接判定（Unity 5 / 2017–2023.1 → 32 位 `U32`；Unity 2023.2+ / `6000.x` → 64 位 `PointerWidth`）；当 `get_unityVersion` 被裁剪时，经 `/proc/self/mem` 只读跟踪 `il2cpp_gchandle_get_target`（最多 2 层直接 `B` 跳板）并按 `w0`/`x0` 指令特征自动判定，畸形/不可判定时 fail-closed |
| Unity 启动前渲染线程 | `6000.0.61f1` ARM64 `libunity.so` | 校验 ELF header/note/build ID/文件长后，才允许通过 sealed `boot.config` 与 `-force-gfx-direct`/`-force-gfx-mt` 覆盖三项线程开关 |
| 退出清理顺序与 Presentation 路由 | `2020.2.2f1` (`19083b85…`)、`2021.3.56f2` (`6456fbdd…`)、`2021.3.14f1c1` | 共享终态关闭禁止额外注入 `nativePause`（否则在 `nativeDone` 释放流音频前提前停混音器导致死锁）；Framework 默认无虚拟 Presentation 路由，仅经验证 profile 按需开启 |
