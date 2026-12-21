# 运行策略与性能决策

本页合并配置与所有权策略、性能测量口径、已采用/拒绝的优化取舍与负面实验记录。设备与五标题范围见 [SUPPORT](SUPPORT.md)。

## 内存模式与资源流 (`[runtime]`)

loader 在初始化前解析 `[runtime]`，非法类型/范围直接拒绝：

| `memory_mode` | 每条 Java 资源流 | 同 VM 载荷预算 | 标题音频预加载 |
|---|---|---|---|
| `low_memory` | 0（直读） | 0 | 关 |
| `balanced`（默认） | 8 KiB | 1 MiB | 保留 |
| `performance` | 64 KiB | 16 MiB | 保留 |

- 显式 `stream_buffer_bytes`（`0..1048576`）、`stream_buffer_budget_mib`（`0..1024`）、`preload_audio` 覆盖模式默认。0/1/16 MiB 是按需缓冲上限，不是 Unity 总 RAM 上限；存档、可变文件和大块读取直读。
- `Context.getObbDirs()` 按 `[paths].android_obb_dirs` 顺序返回，未配置回退 `android_external_files` / 游戏工作目录。
- `[runtime] cpuinfo_snapshot = false`（默认关闭）：实测回切未见稳定净益，不作通用默认。

## 安装目录、工作目录与 Android 包

`paths.game_files` 从启动目录定位。启动器切换工作目录前通过
`HostConfig::bind_game_paths` 将 Android 配置路径绑定到游戏根目录。
例如游戏目录为 `./gamedata/` 时，同目录的 OBB 使用 `android_obb_dirs = ["./"]`，
仅有真实拆分 APK 时才在 `android_source_dirs` 中填写文件路径。解包资源和 PAD 资源包省略此项。
`../conf/` 仍指向同级存档。
资源列表中的 `./gamedata/` 表示游戏根目录下的同名子目录，目录缺失时也按该路径解析。

`getPackageCodePath` 和 `getPackageResourcePath` 对带 assets 且无 base.apk 的
解包目录优先返回进程持有的目录描述符路径。无法核实别名时保留真实路径。
当 OBB 与解包目录相同，`getObbDir(s)` 也使用同一个别名。只缩短包路径仍可能让
Unity 在初始化时从 OBB 接口读到过长的宿主路径。独立 OBB 目录仍保留配置语义。
目录描述符仅在当前进程内有效，不能写入配置或用来定位存档。

## 日志与生产身份

- 默认仅输出显式 `ERROR`/`FATAL` 与 JNI 异常；Android `liblog` 默认仅放行 `ERROR`/`FATAL`。常规初始化、模块枚举与诊断统计需显式设置 `RUDROID_DIAGNOSTICS=1`。
- 可选日志能力（如 `platform_log_stderr`）经 `register_log_sink` 挂载，未部署时回退内置 `stderr`。
- 正式发布要求每个镜像含正向 `rudroid_release_build_marker` 且无 Debug/测试/探针标记，由 `deploy-select.py` 与 `host` loader 双重拦截。

## 呈现、GLES 与可选 Vulkan 后端

- **默认呈现**：`internal` 保留用户尺寸、滤镜与帧目标，按当前 GL 快照省略冗余设置。`gpu.renderScaleHalfPrecision = false`、`gpu.glesWholeBufferInvalidate = false` 默认关闭（后者需 `--diag-probes` 与 `RUDROID_DIAGNOSTICS=1` 验证）。
- **可选 Wayland 原生缓冲**：`gpu.presentationBackend = "wayland_native"` 要求显式精确尺寸与 `renderScaleSharp = false`，失败退回 `internal`。
- **可选 Vulkan（`gpu.graphicsApi = "vulkan"`）**：需 Vulkan kit、Wayland、SDL 2.26+、单 guest instance/device；`gpu.vulkanRenderFilter` 仅支持 `linear`。
  - 需要独立 WSI layer（如 Arm Mali 系统驱动）时，配置 `VK_LAYER_PATH`、`RUDROID_VULKAN_WSI_LIBRARY`、`RUDROID_VULKAN_WSI_LAYER`（默认 `VK_LAYER_RUDROID_wayland`）并设 `DISABLE_WSI_LAYER=1`；系统 ICD 已原生提供 `VK_KHR_wayland_surface` 时可直接走原生路径。
  - 可选 `vulkan-malisx2/` 为独立 Linux ICD 包（非 capability），仅游戏子进程按 `VK_DRIVER_FILES`/`VK_ICD_FILENAMES` 选用，配合 `RUDROID_WSI_HEADLESS_SURFACE=1` 载体适配。
  - 无系统 Wayland 时可由启动器只读挂载 PortMaster Weston + 局部客户端包（GLIBC≥2.29）；**仅 TrimUI/A523 丝之歌**设置 `RUDROID_WAYLAND_FORCE_RENDERER=1`（`WESTON_FORCE_RENDERER=1`）强制全尺寸合成规避缩小缓冲竖纹。
  - 菜单准入取“已登记机型+设备树 ∩ `--graphics-features` ∩ `--probe-vulkan`”交集。

Unity、NX 与 Wine 的 Vulkan 入口可复用进程私有的 ICD 挂载方式。RG VITA Pro 的 g24 BC 适配及各入口的验收范围见 [Vulkan BC 补丁](../capability/linux/vulkan_bc/README.md)。

### A523 丝之歌 GLES vs Vulkan 内存实测（75% 渲染、50% 装饰物、5 次中位 MiB）

| 路径 | 常驻 PSS | SwapPSS | PSS + SwapPSS | MemAvailable |
|---|---:|---:|---:|---:|
| GLES | 536.67 | 437.63 | 974.30 | 81.92 |
| Vulkan 全尺寸合成（含 Weston） | 475.78 | 519.31 | 995.09 | 83.88 |

常驻少约 60.89 MiB、换出多约 81.68 MiB、逻辑合计多 20.79 MiB，不能宣称整体省内存；1 GiB 上仍有换页、停顿与音频 underrun。

## 线程、输入、内存回收与退出策略

- **Unity 启动前渲染线程 (`unity.render_thread_mode`)**：默认 `engine`；仅对精确 `6000.0.61f1` ARM64 开放，设为 `memory_mode` 时按 `low_memory`→`single` (`-force-gfx-direct`)、`balanced`→`engine`、`performance`→`multi` (`-force-gfx-mt`) 映射；`multi` 会增加 CPU 与数十 MiB PSS。
- **可选渲染线程分配 (`gpu.separateRenderThread`)**：默认 `false`，仅 TrimUI/A523 丝之歌开启（`renderThreadName = "UnityGfxDeviceW"`）。要求 1 高容量核 + 2 等容量低核拓扑，首次成功呈现时由渲染线程自行迁移一次；低画质 640×360 同进程回切 GLES 36.84→20.15→36.68、Vulkan 39.60→20.35→39.80 present/s，1280×720 全特效 GLES 约 14.08→9.80→14.02（仍未稳 30 FPS）。
- **可选 FMOD 混音线程分配 (`sdk_fmod.separate_mixer_thread`)**：默认 `false`，仅 TrimUI/A523 丝之歌 Vulkan 路径开启；GLES 未见净收益。
- **帧率上限**：默认 `unity.target_fps = 90`、`unity.render_sleep_us = 0`，仅补本帧剩余等待。`unity.log_frame_progress = true` 开启 <9 KiB 固定直方图。
- **输入**：`input.synthesize_trigger_keys = true`、`input.android_xbox360_identity = false`；Android Build manufacturer 默认 `Rudroid` 避免误选桌面手柄布局。
- **noexec 执行视图**：由 Launcher Pack 统一维护（`crates/portkit-launcher/src/exec_view.rs` / `portkit-debug-launch`），建私有 exec 挂载无资源复制或常驻进程。
- **Unity 内存压力回收 (`[unity_memory]`)**：默认五标题不部署；显式启用时须与 `il2cpp_patch` 同 kit，默认 `reserve_mib = 64`、`recovery_mib = 128`、`cooldown_ms = 30000`、`unload_unused_assets = false`、`collect_managed = false`；额外卸载仅允许精确 `6000.0.61f1` ARM64。`diagnostic_only = true` 仅只读采样不回收。复用系统 swap/zram，不改 swappiness。
- **正常存档后快速进程退出 (`unity.fast_exit`)**：默认 `false`，仅丝之歌启动器启用——仅在引擎正常请求停止且 `SharedPreferences` 同步落盘成功后直接 CLI `_exit`，跳过 `nativeDone` 析构等待；失败、快捷键与限帧测试走完整清理。

## 测量口径与被拒绝策略

**测量铁律**：
- `render`/`swap`/`present` 成功计数 ≠ 屏幕独立有效帧（曾出现满屏竖纹且零驱动报错）；必须实屏、输入、PCM 音频、存档重读分别确认。
- CPU 按单逻辑核 100% 计；RSS/PSS/SwapPSS/GPU 记账不能机械相加；截图与重诊断放性能窗口外；追踪必须零丢样（检查 overrun/dropped 字段）。

**已验证无通用净收益、保持关闭/不进入默认的策略**：
- **ThinLTO / PGO**：仅作用于宿主 Rust 代码，不优化闭源 Unity/IL2CPP/驱动，对照未见净收益（已移除脚手架）。
- **缩小引擎池 / 额外 GC / 批量 AssetBundle 卸载**：虚拟容量减小不等于物理回收，反而带来回调与重载卡顿。
- **呈现半精度 / 强化缩放 / framebuffer 提示 / `cpuinfo_snapshot`**：局部或个别标题有回退，不设默认。
- **长音频取消预加载**：黑神话像素版 RK3566 固定场景虽减 ~46.5 MiB PSS，但增加解码 CPU 与过渡延迟风险，不改公共工具默认。
- **离线 ASTC / BC 转换**：`tools/unity_assets.py` 自动按原像素回退并保护字体/CPU 可读/数据纹理；文件体积减少不能折算为同等运行期 PSS 或 FPS 提升。
- **板级 DMC/DFI 与驱动调参**：不改系统频率/governor，音频仅用有界缓冲与回归（`audio_ab_buffer.rs`、`audio_device_disk.rs`）。
