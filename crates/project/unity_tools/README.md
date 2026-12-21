# Rudroid Unity Tools (`rudroid-unity-tools`)

独立的离线/端侧 Rust CLI 工程（独立 Cargo Workspace，被父 `crates/Cargo.toml` 显式 `exclude`，**绝不编入游戏运行时 kit，也不影响 `runtime_build_id`**）。

## 设计原则与依赖策略

- **用户侧零额外运行环境**：最终用户和掌机端无需安装 Python、Node.js 或其他解释器，直接运行原生 Rust 可执行文件（ARM64 Linux 产物审计 `GLIBC ≤ 2.28`）。
- **离线、可复现构建**：不强求源码侧极端零依赖；后续扩展需要复杂格式能力时，允许在固定离线缓存中引入成熟、可审计的 Rust crate 与原生库，避免重复造轮子（当前 Stage 1 仅依赖 `std` + 系统 `libz`）。
- **低内存与解包完整性优先**：ZIP/APK/XAPK 读取与 Deflate 解压全程采用 64 KiB 固定缓冲流式读写与增量 CRC-32 校验（O(1) 峰值内存）。暂存目录建在与 `--out` 同一挂载点（新建目录在父目录原子 `rename`，已有目录在目录内暂存并带事务回滚日志），任意中途失败均回滚已移动条目且保留用户原有文件，不阻挡重试。XAPK 临时 split 默认落在磁盘工作目录（支持 `--work-dir` 显式指定，避免吃光掌机 `/tmp` tmpfs）且每处理完一个 split 立即删除。安全限额保留默认值并支持 `--max-entries` / `--max-member-bytes` / `--max-total-bytes` / `--max-temp-bytes` 按大游戏覆盖，写入前按剩余预算拦截。
- **与 Launcher Pack 归档层的明确边界**：Launcher Pack 的 `appmanager-core`（`zip` + `sevenz-rust2`）负责玩家 Port/TrimUI 安装包的 ZIP/7z/加密包识别与事务安装；本工具只负责 Android Unity 专属的 **APK / XAPK / Play Asset Delivery（PAD）布局**、IL2CPP 元数据与插件校验，不重复做 7z/通用包安装器。
- **不与上游 `pmu` 重复建设**：桌面 Mono 的纹理/Shader/音频转换与 `android-data` 继续优先对接上游静态 `pmu`；本工具按实际缺口分阶段收敛。

## 目录结构

```text
unity_tools/
├── Cargo.toml
├── src/
│   ├── lib.rs / main.rs
│   ├── apk/             APK、XAPK 探测与原子解包
│   ├── archive/         流式 ZIP/ZIP64 读取、流式 DEFLATE 解压、增量 CRC-32
│   ├── metadata/        IL2CPP global-metadata.dat 解析与游戏结构分析
│   ├── plugin/          TOML / Lua 规则与沙箱静态校验
│   ├── json.rs
│   └── sha256.rs
└── tests/
    └── stage1_integration.rs
```

按实际功能增长拆分模块，不提前建空目录。

## 当前子命令（Stage 1）

| 子命令 | 职责 | 替代/对标的分散入口 |
|---|---|---|
| `apk inspect <file>` | 识别普通 APK 与 XAPK 分包，输出容器哈希、分包、ABI、原生库、元数据、SDK 摘要与跨分包路径冲突（JSON） | `ports/soulknight/prepare.py` 通用部分、`ports/terraria/patch/patch.bash` |
| `apk extract <file> --out <dir>` | 暂存目录原子解包 `lib/<abi>/*` 与 `assets/*`（流式 64 KiB 解压、增量 CRC-32 与精确大小校验、跨分包重名拒绝、Zip Slip/软链拦截，支持 `--preserve-apks` 保留原始 APK 字节与 `apks/source.json` 回执） | 同上 |
| `inspect <gamedata> --output <dir>` | 只读解析 IL2CPP `global-metadata.dat`（v24–v31）与原生 `.so` SDK，输出 `game/assemblies/classes/methods/fields/capabilities.json` | 与 `tools/rudroid_sdk.py inspect` 同构，无 Python 依赖 |
| `plugin-check <path> [--analysis <dir>]` | 静态校验 TOML `[[il2cpp_patch]]` 与 Lua `unity.rule {}` 语法、沙箱规则及元数据匹配 | 与 `tools/rudroid_sdk.py plugin check` 同构，无 Python 依赖 |

## 构建与测试

```sh
# ARM64 Linux Release 构建与测试（固定 Docker 镜像 + 离线模式 + GLIBC <= 2.28 审计）
bash crates/scripts/docker-rust.sh unity-tools
```
