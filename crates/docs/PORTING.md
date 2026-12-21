# 掌机游戏移植执行指南

按 **4 个硬里程碑** 推进，先复用已有平台记录、配置与 capability，只补具体缺口；单次改动只归因一个问题，不跨阶段宣布成功。

## 里程碑 1：设备/游戏预检与最小装载

**设备预检**（适配单位 = 设备 + 固件 + 启动方式 + 游戏版本）：
- 用 SSH/ADB 核查：用户态 ELF 架构与 GLIBC（64 位芯片 ≠ 64 位用户态）、内核页大小、实际 RAM/Swap/cgroup、挂载 `exec`/`noexec`。
- 核查真实显示与音频栈：SDL 编译与实际 video/audio driver、Wayland/X11 或 KMSDRM/GBM、`libSDL2`/EGL/GLES/`libmali` 的 `DT_NEEDED`。Vulkan 须分开验 Wayland 会话、loader、ICD 与真实 swapchain（专有 Mali 可能只有 `card0`/`mali0` 无 `renderD128`）。

**游戏预检**（只读盘点，用 `file`/`readelf`/`nm`/`strings`/`objdump` 或 `tools/unity_port.py check`）：
- 精确 Unity build、每个 SO 的 ELF ABI、脚本后端（IL2CPP 的 `libil2cpp.so` + metadata，或桌面 Mono 经 [tools/README](../../tools/README.md#桌面-unity-移植准备) 制备并启用 `unity_mono`）。
- 全部原生插件/PInvoke、JNI 类与签名、Asset/OBB/PAD 命名空间与压缩格式。
- **通过证据**：原生库实际映射、符号解析、构造函数、`JNI_OnLoad` 与引擎/脚本初始化完成（fixture 不充当真实游戏）。

## 里程碑 2：画面、输入与音频

- **画面**：实际创建窗口/context 并 present，实屏确认标题、菜单与关卡（`nativeRender` / `swap` 返回 ≠ 画面无条纹或黑屏）；合成器旋转不重复做，记录物理输出与 guest 渲染尺寸。
- **输入**：实测菜单、移动、动作、轴/扳机/HAT、释放与 Select+Start 退出组合；游戏阶段禁止叠加 `gptokeyb`。
- **音频**：持续音乐/音效输出，确认数字 PCM 路由、回调与停止/join 清理。

### 手柄输入路由

未设置 `input.mode` 时沿用 `input.controller`。原生手柄使用 `native`。
`auto` 优先采用已声明的原生支持，只有 `controller = false` 时才读取游戏的
`input.adapter`（`tck` 或 `touch`）。它不通过加载某个库推断玩法。

使用 SDL 和 Unity IL2CPP 的 Touch Controls Kit 游戏需随包启用 `il2cpp_patch`。
默认按 `joystick 1 button 0` 至 `9` 和 `joystick 1 analog 0` 匹配。
先验证编号再给动作命名。未匹配的控件保留原可见状态。

```toml
[input]
mode = "tck"
hide_virtual_controls = true

# 以下仅在需要覆盖默认值时填写，标识取自诊断日志 [TCK]。
[input.tck.mapping]
a = "Jump"
left_stick = "joystick 1 analog 0"
```

`input.tck.overrides` 留给菜单保存玩家选择，空字符串恢复游戏映射。
普通单点触屏游戏可选 `mode = "touch"` 并在 `[input.touch.mapping]` 中写
`a = "0.85,0.70"`，表示从输出画面左上角起的宽高比例。该路径不支持多点同时按住。
验证时区分 SDL 事件、TCK 状态和实际焦点或动作变化。

## 里程碑 3：存档、重读与干净退出

- 游戏内保存 → 正常菜单退出与快捷键退出分开验证 → 启动全新进程重读存档与语言/设置，确认未破坏原始数据目录。
- 失败路径自动收集 linker/游戏日志、ELF import 与内核记录；黑屏先查日志与内存，不靠单条 GPU 日志猜根因。

## 里程碑 4：稳定性、性能对照与发布打包

- 持续场景运行与重启检查：记录 RSS/PSS/SwapPSS/VmHWM、重载与 OOM/崩溃。
- 性能对比固定画质、尺寸、帧目标、存档种子与运行库，单变量 A/B，测量口径与负面经验见 [RUNTIME-AND-PERF](RUNTIME-AND-PERF.md)。
- 优先游戏目录内 `LD_LIBRARY_PATH`/shim，不修改系统 libc/GPU/启动文件；最终走 [BUILD-DOCKER](../../BUILD-DOCKER.md) 整套纯 Release 构建与 `deploy-select.py` 单步审计交付。
