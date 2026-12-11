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
