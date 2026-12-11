# Soul Knight NS

Switch 1.2.0、Unity 2018.4.12f1 IL2CPP 的 ARM64 Linux 原生适配，题号 `0100a0800b83a000`。
仅接受匹配模块身份；原 SDK、模块、资源、字体与生成着色器由玩家显式准备，不进入公开源码。

共享 NS/NVN 实现在 `dm/host/`、`dm/gfx/nvn/`；本目录提供标题服务、原 Unity 尺寸重建与独立构建身份。
玩家启动、设置、资源装配和档案保持归
[Launcher Pack](https://github.com/jenny92-tech/portmaster-launcher-pack/tree/main/ports/soulknight_ns)。

## 构建

`build.py` 只复用已存在且身份匹配的交叉构建镜像与 Vulkan 头文件，不获取工具链或驱动。
从 Rudroid 根目录进入 `crates/project/nx_loader/`。设置 `D2R_VULKAN_HEADERS` 指向已有 Vulkan-Headers include 目录，或沿用项目内 `dm/linux/out/toolchain/vulkan-headers`，然后运行：

```sh
python3 dm/linux/soulknight_ns/build.py
python3 dm/linux/soulknight_ns/build.py --backend gles
```

输出分别为 `dm/linux/out/soulknight_ns/` 和 `dm/linux/out/soulknight_ns_gles/`，
含 stripped ARM64 ELF 与真实源码收据。GLES 使用独立实验身份，不能通过 Vulkan 正式产物门禁。
两种后端需要各自完整的离线着色器 bank；可构建不等于全部阶段已编译或整游验收。

## 不变量与验证范围

- `resolution_policy.h` / `aspect_policy.h` 只额外接纳所选精确内部尺寸，保留其他请求的原标志与判定；通过原 Unity 接口重建相机/UI。
- `module_mapping.h` 将 `DATA_OFF` 前的完整页做私有文件映射。数据段保留匿名后备，供原 SDK 的线程栈借用。重定位、RX 封页和尾页补零仍按原装载契约执行。`alias_backing.h` 保护别名、活邻页、空间准入及撤回后再曝光清零。
- Vulkan 常量快照/可见性前缀与 GLES 常量版本/有条件同步过滤均保留真实写者、观察者、GPU 完成和最终回写。
- 默认关闭的纹理缓存、热池和延后回收候选不因源码存在而自动启用；预算与文件后备并不等于实际节省 RAM。

已有 MiniLoong G52 Vulkan 和 TrimUI G57 Vulkan/GLES 的有限菜单、地牢及退出观察；
不同 API、驱动、场景和测量构建分别记账，不承诺全关卡、稳定 60 FPS 或任意 1 GiB 设备可玩。
GPU 字节/像素、文件映射与 A64 夹具在 `dm/linux/tests/` 和本目录 `tests/`，不得用合成检查替代设备验收。

### RG VITA Pro 的模块按需驻留

2026-12-11 在 RK3576 / Mali-G52 g24p0、ANBERNIC V1.0.1、Linux 6.1.99 上，使用 Vulkan 私有 Wayland WSI、100% 16:9（源裁剪 640×360，输出 1920×1080）测量。使用同一个 Release ELF（源码指纹 `7eede806`）和原有准备资源，隔离新档，按关、开、开、关切换 `DM_LINUX_MODULE_FILE_BACKING`。标题初始画面和按确认后显示「新游戏」的菜单各收集 6 秒，均以截图核对。

| 指标 | 关 | 开 |
|---|---:|---:|
| 进程 RSS 峰值 | 790.0 MiB | 757.2 MiB |
| 标题 PSS | 442.8 MiB | 405.6 MiB |
| 「新游戏」菜单 PSS | 485.8 MiB | 461.1 MiB |
| 「新游戏」菜单匿名 PSS | 470.0 MiB | 404.6 MiB |
| 「新游戏」菜单 NVN 呈现速率 | 60.05/s | 60.03/s |
| 「新游戏」菜单帧间隔 P95 / P99 | 21.00 / 22.00 ms | 21.26 / 25.51 ms |

表为两轮中位数，采样窗内 SwapPSS 为零。两组均通过 Select+Start 正常退出。首次采集时仅凭确认输入标记了场景，逐轮截图核对后归为「新游戏」菜单。

用卡 2 标准入口选中的系统 Vulkan Wayland 重新做关、开、开、关。截图确认进入同一教程首房间后才计量 6 秒，仍为 100% 16:9、同一 ELF、隔离新档。

| 指标 | 关 | 开 |
|---|---:|---:|
| 全程进程 RSS 峰值 | 795.6 MiB | 766.9 MiB |
| 教程首房间 RSS | 794.3 MiB | 765.7 MiB |
| 教程首房间整机 MemAvailable | 2629.4 MiB | 2716.0 MiB |
| 教程首房间 NVN 呈现速率 | 60.00/s | 60.02/s |
| 教程首房间帧间隔 P95 / P99 | 21.03 / 25.16 ms | 20.21 / 24.15 ms |

表为两轮中位数。教程首房间的 PSS 各轮为关 424.6–485.1 MiB、开 475.7–485.5 MiB，Mali 记账约 198.5 MiB，SwapPSS 为零。驻留下降见进程 RSS 与整机可用量，两者不能相加。两组采样窗均无超过 50 ms 的帧间隔。后续地牢、慢速 SD 和 GLES 的效果各自待测。

整模块文件映射在此构建中两次失败。SDK 借用的 8 KiB 栈落在 `main+0x4ba0000`，属于 `DATA_OFF=0x4613000` 后的可写区。COW 写过的文件 VMA 仍带文件身份，`MapMemory` 会拒绝借用。当前策略保留整个数据边界页的匿名后备，复用原有栈权限与寿命检查。回归夹具 `dm/linux/tests/module_mapping.c` 覆盖非对齐边界、私有写入和填零。

卡 2 的 Vulkan 会话启用了该设置。通过标准设置页以 100% 和自动画面比例启动，同一 ELF 走系统 Wayland WSI，隔离档案完成写入、再次启动及退出回收。

### RG VITA Pro 的闲置 Vulkan 缓冲回收

2026-12-11 的第二组对照沿用系统 Vulkan Wayland、100% 16:9 和上述模块映射。带 HUD 的同一对照 ELF（源码指纹 `4f3ca641`）按关、开、开、关切换 `DM_TEMP_CACHE_IDLE_FRAMES=300`。截图确认教程首房间后各采样 6 秒，再用相同按键序列验证移动及交互。只有 GPU 完成后进入退役队列的缓冲可以回收，300 个呈现帧内复用会刷新寿命。

| 指标 | 关 | 开 |
|---|---:|---:|
| 教程首房间进程 RSS | 755.6 MiB | 708.5 MiB |
| 首房间 Vulkan 临时缓冲记账 | 16.1 MiB | 约 3 KiB |
| 首房间进程匿名 RSS | 458.2 MiB | 458.2 MiB |
| 进程 RSS 峰值 | 763.3 MiB | 760.9 MiB |
| 首房间 NVN 呈现速率 | 60.00/s | 60.01/s |
| 首房间帧间隔 P95 | 21.11 ms | 20.48 ms |
| 后续移动和交互的呈现速率 | 59.89/s | 59.79/s |

表为两轮中位数。闲置退役缓冲释放后，短时稳态 RSS 下降，启动峰值与匿名工作集接近。整机可用内存未形成稳定差异。活动窗每轮各有一次超过 50 ms 的间隔。缩小池读写窗口时 Vulkan 池记账仍为 32 MiB，未收到同样收益。

卡 2 的安装清单在 Vulkan 后端开启退役回收。HUD 由共用的 `crates/capability/linux/status_hud` 采样及排版，Vulkan 和 GLES 提供各自真正使用的设备名称、帧计数与时间；底部居中由会话配置选择。

### RG VITA Pro 的 SDK 匿名页回收

2026-12-12 在同机、系统 Vulkan Wayland、100% 16:9 和隔离新档条件下，把 `smaps` 中的客体 alias 区间与缺页地址、ARM64 调用栈、寄存器和文件读日志对应。两段最大的匿名映射都由多个相邻 SDK 分配合并而成。第一段约 157 MiB，可以追到 SDK 页表初始化、Unity 资源读入和后续拷贝。第二段约 106–110 MiB，可以追到 Unity 纹理数据拷贝和 `dm_vk_write_texels` 写回 NVN 块线性存储。抽到的文件读入中，文件偏移和目标地址的页内偏移不同。已解压或重排的 Unity 副本也有自己的内容和寿命。

和 94012 一样，先核对被释放的实际地址及其所有者。该 SDK 的 `TlsHeapCentral::FreePages_` 把释放的 span 合并到空闲链表，并延后实际物理回收。标题补丁在原分配器锁内仅回收本次释放且至少 256 KiB 的 payload。宿主页仍处于原来的客体物理映射账本中，下一次写入会重新获得零页。启动另有两次合计约 8.1 MiB 的管理表清零，直接归还其中的完整私有页并逐字节保留边界语义。进入这两条路径必须命中该 SDK 构建、原指令和宿主映射检查。

沿用模块文件后备、Vulkan 闲置缓冲回收和 HUD。关闭、同时开启 SDK 两项各跑两轮，另各跑一轮单项。通过截图确认教程首房，然后计量 6 秒，再执行相同的移动和交互输入。下表为两轮中位数。

| 教程首房间或本轮采样范围 | SDK 两项关闭 | SDK 两项开启 |
| --- | ---: | ---: |
| 进程 RSS | 708.3 MiB | 616.9 MiB |
| 匿名 RSS | 457.1 MiB | 347.5 MiB |
| 两段最大 alias 映射的 RSS | 157.4 / 109.9 MiB | 126.8 / 66.7 MiB |
| RSS 峰值 | 761.6 MiB | 676.9 MiB |
| 首房间 FPS | 60.04 | 60.00 |
| 移动及交互 FPS | 59.68 | 59.96 |
| 移动及交互 P99 帧时间 | 30.28 ms | 24.32 ms |

单开管理表清零的进程 RSS 为 703.9 MiB，单开释放路径为 606.2 MiB。两项同时开启时匿名 RSS 为 347.4–347.7 MiB。总 RSS 会随 Mali 驻留波动，采样值 598.6–635.2 MiB。交互窗的每轮仍有一次超过 50 ms 的间隔。标题到教程的过渡窗仍有约 0.7 秒的加载长帧，关闭为 682–711 ms，开启为 732–772 ms。帧率结果覆盖上述教程路线，后续房间和其他设备尚未复测。

实现见 `heap_pages.c` 和 `dm_linux_guest_discard_alias_pages`。合成回归 `dm/linux/tests/anonymous_physical_memory.c` 验证整页回收、原地址复用、相邻活页、只读页、文件映射及回收失败。空闲地址证明来自 SDK 的释放点，累计归还字节会包含反复分配、释放的同一批页，稳态收益用 RSS 核对。

另用同一候选 ELF 按关、开、开、关试验了 Vulkan 纹理写入。启用两项 SDK 回收后，再按块线性的连续 16 字节比较，省去同值的 CPU 写入。真机 DXT5 读回通过全量、局部、带间距写入的像素和原块检查。约跳过 86.4 MiB 累计写入，稳态 RSS 中位数从 599.5 降到 592.8 MiB，匿名 RSS 从 348.5 降到 341.7 MiB。交互窗的最长间隔由 54–58 ms 增至 70–84 ms。卡 2 的标准 Vulkan 会话选择 SDK 两项，分别为 `DM_SOUL_SDK_SPARSE_INIT` 和 `DM_SOUL_SDK_TRIM_FREE_SPANS`。

标准启动器用源码指纹 `e5da4c71` 的 Release 完成预检、进教程及正常退出。首房 HUD 连续读到约 60 FPS 和 627 MiB RSS。配套 GLES 产物核对了启动到标题和退出。

### RG VITA Pro 的进房加载长帧

同一教程路线在进房时出现两段长帧。一次 719 ms 的区间里，Unity 主线程收到 229 个约 3 ms 的 CPU 样本，37 个落在 UnityFS LZ4 解码器。另一个 686 ms 的区间里，这个线程收到 221 个 CPU 样本，其中 69 个在解码器、7 个在其寄存器转换桩。两段分别还抽到 213 和 118 个 minor-fault 事件样本，SDK 小块分配是重要写入路径。第一段同时记录的两个 Vulkan pipeline 创建合计约 1.4 ms。采样使用同一单调时钟与呈现日志对齐。

`DM_SOUL_LZ4_STACK_TABLE=1` 保留 Unity 原版解码器，将短匹配内部读取改为直接用 SP 寻址。原函数在建栈后把 SP 写入客体 x18，短匹配每次读取栈表都经过寄存器转换桩。该指令位置的 SP 与客体 x18 指向同一张表，补丁逐项核对主模块构建、原分支及其桩指令，只写该处一条指令。`DM_LINUX_FRAME_CALLBACK_PACING=1` 在共用的 Linux 呈现回调打印单调时钟，可用相同口径测 Vulkan 和 GLES。

同一个候选 Release 在 100% 16:9、系统 Vulkan Wayland、保留 SDK 页回收的条件下对照。首房的两轮关闭/开启 RSS 分别为 598.8/599.1 MiB、635.8/635.8 MiB，匿名 RSS 约 348 MiB。第一段上传前长帧由 726/819 ms 缩到 696/722 ms。第二段的呈现回调间隔仍有波动。首房及移动交互均约 60 FPS。高量 CPU/SVC 采样会扰动帧时间，长帧对照关闭了内核采样。

内存按实测地址和所有者排查。一轮约 600 MiB RSS 的首房快照里，客体 alias 映射占约 276 MiB，其他匿名页约 70 MiB，三个 guest 模块的文件页约 62 MiB。Mali 对该会话另有约 141 MiB 的账户读数。在 Unity 主线程上读取原版 Profiler 内部调用，首房的逻辑已分配量约 393 MiB，未使用的保留空间约 11 MiB。独立的 LZ4 包装计数从过渡前的第 1450 帧到首房第 1880 帧，额外记录 2,548 次解码，累计产生约 317 MiB 输出。

原 `common`、`hall`、`level-objects` 是单块 UnityFS 包，解码数据分别约 76、26、37 MiB。整组和仅替换 `tutorial` 的 128 KiB LZ4 分块试验都通过内部文件逐字节比对，原版加载流程在实机抛出异常。把 SDK 归还阈值降到 64 KiB 后启动阶段超时。系统交换链由三张减为两张时，Mali 的稳态分配读数仍约 141 MiB。本机系统 Vulkan 报告 `textureCompressionBC=false`。

教程首房用原版 `Resources.UnloadUnusedAssets` 做独立隔离档试验。Unity 已分配量降约 0.32 MiB，稳定窗匿名 RSS 从 347.7 到 347.3 MiB。卡 2 标准 Vulkan 会话选择 LZ4 栈表修复。源码指纹 `ce86bc13` 的 Release 完成安装预检、进教程和正常退出，首房 HUD 连续读到约 60 FPS 和 627 MiB RSS。

2026-11-12—15 的历史固定构建有下列有限对照：

| 设备与场景 | 呈现速率观察 | 条件与限制 |
|---|---|---|
| MiniLoong RK3566 / G52 g13p0、Vulkan/Wayland、角色选择大厅 | 约 17.5→57.3/s | 同一 ELF 开/关/关/开，双方启用 snapshot，仅改变 shader-barrier flag；计时/抓图诊断相同，不是战斗或物理刷新率 |
| TrimUI A523 / G57 r32p0、GLES/KMSDRM、角色选择大厅 | 约 8.28→41.13/s | 同内部尺寸，常量版本/合并与有条件同步过滤；未跳过绘制 |
| 同一 TrimUI GLES 的有限真实战斗 | 窗口中位数约 55.87/s、最低 24.08/s | 含抓图且不是固定回放；不据此算战斗提帧比例或承诺稳定 60 |

2026-11-16 审计修正版在 MiniLoong RK3566 / 4 GiB、Loong 1.4.0.52、系统 Wayland 上复测：
Vulkan 100%/4:3 进入实际敌人房间，观察到攻击、受伤和浮字，正常退出并回收子进程。
该实战测试后段（包含结算）的进程 PSS 约 514–527 MiB、Swap 为零；不是固定战斗回放，
不含全部 GPU/系统开销，也没有匹配的旧版同场景 A/B。
新设置页交接 GLES 75%/16:9 后可进入角色大厅，诊断窗口约 22–40/s；Vulkan 50%/16:9 也完成启动/退出。
这些测试使用隔离档案及独立 ADB 调试执行视图，不能代替固件菜单点击、扬声器或全关卡验收。

上述 MiniLoong 和 TrimUI 历史验证未建立整体内存减少结论。MiniLoong 的较早 GLES 试验约 5–8/s，条件不同，
不能据此计算这轮提帧比例；此设备的 GLES 战斗仍未验收，不同 GPU、驱动、呈现路径与场景不能直接互套。
