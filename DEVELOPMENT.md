# Rudroid 开发规范与已知陷阱

构建与发布命令见 [BUILD-DOCKER.md](BUILD-DOCKER.md)，当前支持范围见 [SUPPORT.md](crates/docs/SUPPORT.md)，ABI/EngineProfile 契约见 [COMPATIBILITY.md](crates/docs/COMPATIBILITY.md)，配置与性能取舍见 [RUNTIME-AND-PERF.md](crates/docs/RUNTIME-AND-PERF.md)。

## 核心术语与参考边界

- **Capability**：带 descriptor 的独立动态库（`android/`、`linux/`、`unity/`、`engine/`），能力间不直接链接；跨插件权威状态归 `rudroid-host-core` 与共享 VM。
- **Build-once Kit / Deploy Selection**：全 workspace 同一次构建指纹（`runtime_build_id`），部署时按标题成员表拷贝子集；loader 拒绝混套与非生产成员。
- **Host Config / Reply Catalog**：TOML 宿主配置容忍未知键，但字段存在不代表消费者已实现；Reply Catalog 为独立同构建二进制，不合并为 TOML。
- **Bogodroid 历史参考**：Bogodroid 为独立[知识库](https://github.com/jenny92-tech/Bogodroid)，历史 C++ 实现从其 Git 记录按明确提交对照，不要求相邻 C++ 源码树；固定偏移、ABI 与生命周期仍须在 Rudroid 实测验证。

## 模块归属

| 适用范围 | 归属与要求 |
|---|---|
| 通用 ELF/Bionic/JNI、句柄、文件与资源所有权 | 现有 `android/`、`linux/` 服务及 `common`；不识别游戏名或 Unity 偏移 |
| Unity 生命周期与版本 ABI | `player_lifecycle` 共用流程，profile 的 Spec/原生门控表达版本差异 |
| 显示/音频/输入后端 | `host_platform` 仅启动期选择，native 资源归实际适配器；音频/输入经共享 VM 交互 |
| FMOD/Burst/helpers 等库级兼容 | `capability/android/addon/`，不复制进 host-core/CLI 或单游戏 |
| 单游戏托管类型、HUD、资源或 native 补丁 | `unity/gamepatch/<title>`，package + 完整版本/签名门控 |
| 非 Unity 引擎 | 实现 `Kind::EngineProfile`（零 Unity 参考 `engine_native_activity`），不依赖 `unity/common` |

原生 C/汇编仅经 `native-build` 编译；沿用显式文件布局，不新建 `mod.rs` 或 `build-*` 目录。能力 id、Docker 镜像名与导出符号为既有契约，改名须同步全部消费者。

## 内存安全与生命周期 Review

- 业务代码使用 `common`（`JniEnv`、`HostApiV0`、`HostStr`、`HandleTable`、typed detour）和 `unity/common` 的安全封装；无 `unsafe` 模块保留 `#![forbid(unsafe_code)]`，`common/tests/unsafe_boundaries.rs` 守住 JNI/HostApi 唯一封装入口，每块 `unsafe` 保留 `// SAFETY:` 理由。
- 重点审查 7 个边界：原生指针/句柄归属与失效、JNI local/global/weak 作用域、托管对象 GC root 配对释放、IL2CPP 完整签名与未知版本拒绝、回调线程与锁不跨外部调用、DSO/GPU context owner 与销毁次序、部分初始化与重入退出幂等释放。
- 成功加载的 capability、guest 代码与 SDL session 保持进程有效期。`nativeDone` 前等待所有在途玩家回调返回；共享终态关闭**不得**额外注入 `nativePause`，音频须 `stop`/`join` 后释放。

## 已知适配陷阱

| 误判 | 正确处理 |
|---|---|
| 芯片 64 位就能用 ARM64 kit | 分别确认用户态 ELF、GLIBC、页大小和驱动链。 |
| SDL 有 driver 或 Docker Mesa 通过就算能用 | 实机确认窗口/context/present、输出与 guest 尺寸、声音和输入。 |
| 原生 EGL swap 成功就代表屏幕更新 | 主窗口须经 SDL 绑定并交换（KMSDRM 含 page flip）；worker pbuffer 保留原生 EGL，切线程同步 SDL 绑定，不叠加两次 swap。 |
| GPU 支持 Vulkan 就能切后端 | WSI 需可用 Wayland 会话、Wayland 版 SDL 与 Vulkan loader；不复制他机驱动或绕过 `--probe-vulkan` 门禁。 |
| 配置能解析就代表功能可用 | 追到消费者与实际执行；支持范围查 [SUPPORT.md](crates/docs/SUPPORT.md)。 |
| 统一前缀只是文字替换 | 核对导出及内部 native linker 名；zlib 公开 resolver 与内部 C 查询须分名防递归；ELF 夹具字符串表偏移同步。 |
| `mmap` hint 就是可用跳板页 | 指定页只用 `MAP_FIXED_NOREPLACE` 并核对返回地址。 |
| 再加一套按键映射更兼容 | Rudroid 已拥有原生游戏输入与 Select+Start 退出；游戏阶段禁止叠加 `gptokeyb`。 |
| 已有数字按钮就是完整手柄 | 核对名称/ID、轴/range、扳机、HAT、remap、热插拔释放；Android Build 默认 `Rudroid` 避开 Linux 布局。 |
| `nativeRender` 返回就是游戏帧 | 确认标题/菜单/关卡、移动、声音、存档重读与退出；首帧前 `false` 可重试，运行后 `false` 表示引擎停止。 |
| 拦截 `Application.Quit` 只影响启动器 | 全局拦截会吞掉正常菜单退出；丝之歌仅在完整元数据校验的 UI/`MoveNext` 原调用链内放行。 |
| “跳过启动页”就不会显示 | 丝之歌保留原 Start/按钮事件，只在首次绘制前隐藏已验证子面板，不禁用推进流程的启动器对象。 |
| 丝之歌正常退出长时间停在 `nativeDone` | 仅丝之歌在引擎正常停止且偏好同步落盘后走 CLI `_exit`；失败、快捷键、限帧测试走完整清理，不设为通用默认。 |
| guest 失败就直接普通退出 | 先显式停止并 join 服务、刷新偏好，再非零 `_exit`；不经 host `atexit` 重进已清理的 Unity 状态。 |
| 资源减少或池变小就是优化 | 区分虚拟容量、驻留、换出与缓存；少量内存不抵消扫描、堆外分配或卡顿。 |
| UnityPy 能重读就说明原生 Unity 能加载 | 流式纹理内联重排曾在 Unity 6 引发越界与 OOM；保持原序列化头、对象位置与流式存储并独立校验。 |
| SD `noexec` 只影响可执行文件 | guest SO 会触发匿名复制回退；开发调试由 Launcher Pack `portkit-debug-launch` (`exec_view.rs`) 提供私有 exec 挂载，源 SO 运行中不可改写。 |
| 批量卸载等于 Unity 自动回收 | `UnloadAllAssetBundles` 与 `UnloadUnusedAssets` 分开验收，额外 GC/卸载默认关闭。 |
| 配置写入就代表生效 | 路径固定到真实游戏根；曾因 Scanner 只认 `\A` 不认 `\z` 导致整段 `boot.config` 未读。 |
| 有语言整数就能下次恢复 | 丝之歌启动读 `M2H_lastLanguage` 字符串枚举名，不读旧 `GameLang` 整数。 |
| 包装器 safe 就能忽略原生生命周期 | SDL2 0.37 模式包装曾借用已销毁临时结构；改用具名 C 值并仅在 context current 后查询像素属性。 |
| 无事件就说明没有重载 | 先用实际入口正向控制，按字段检查 overrun/dropped，不拿丢样窗口作负面证明。 |
| 换成纯 Wayland 抓屏就完全安全 | LoongOS 1.4.0.36 的 Weston 曾触发 `pending_capture_list` 断言；停用该外部捕获，合成器丢失后的退出 0 不算通过。 |
