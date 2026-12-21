# Rudroid 快速适配与调研插件 SDK

本目录面向开发者与 AI，用于**无需安装 Rust、无需 Docker 重编**，直接基于预编译的 ARM64 Release kit 对新 Unity 游戏进行结构分析、微调验证、方法调研与性能对照。

> **默认不启用、按需加装原则**：GitHub Release 统一打包发布全套同 kit 制品（含全部运行时能力、`libplugin_lua.so`、`bin/rudroid-unity-tools`、`tools/rudroid_sdk.py` 与 `sdk/`）。单个游戏默认部署清单不带 Lua/调试插件（平时用不了，零额外体积与开销）；需要调试或微调时，直接把对应插件加进游戏运行时目录并放上 Lua 脚本即可，无需重新下载或重编。验证稳定的复杂逻辑可按需沉淀回 Rust capability；高频微调规则可直接以纯 TOML L1 原生规则运行，与手写 Rust 同等性能。

## 三级执行模型

| 等级 | 方式 | 运行开销 | 典型用途 |
|---|---|---|---|
| **L1（纯原生规则）** | TOML `[[il2cpp_patch]]` 或 Lua `unity.rule {}`（初始化后立刻关闭 Lua VM） | 与手写 Rust 原生 detour 同级；纯 L1 运行期 0 Lua 内存 | 字段按名缩放/冻结、条件临时改写+异常安全自动还原（`temp_override`）、缺失资源字符串回退（`string_fallback`）、1–4 浮点 HFA 结构体参数覆写（`set_hfa`，如 `Rect`/`Color`/`Vector2/3/4`）、对数采样调用计数（`trace`） |
| **L2（可选受控 Lua VM）** | 部署 `libplugin_lua.so` 并使用 `on_scene_loaded` / `unity.hook` | 默认 2 MiB 硬内存上限 + 200k 指令预算，事件触发，无轮询线程 | 场景切换动态调 `target_fps`、低频行为调研、快速原型 |
| **L3（原生 Rust）** | `crates/capability/` | 原生 Rust | 跨调用多钩子复杂状态机、渲染/WSI 管线、Android JNI/反作弊壳引导 |

> 支持范围：Unity 5 / 2017–2023.1（32 位 `U32` GC Handle）及 Unity 2023.2+ / `6000.x`（64 位 `PointerWidth` GC Handle）自动识别，无需逐版本白名单；裁剪 `Application.get_unityVersion` 时自动通过只读 AArch64 指令特征判定。方法签名同时支持标量、引用、C# `enum` 及 1–4 通道 `f32` HFA 参数与返回值。

## 快速工作流（免 Rust / 免 Docker）

### 0. 下载预编译全量 Release（由 CI 自动发布）
从 GitHub Releases 下载最新 `v<YYYYMMDD>-<前6位kit哈希>` 对应的 `jeloader-arm64-linux-*.tar.gz`（一套全量，含全部同构 ARM64 `GLIBC ≤ 2.28` 运行库、`libplugin_lua.so`、`bin/rudroid-unity-tools`、`tools/rudroid_sdk.py` 与 `sdk/`）并解压：

```sh
tar -xzf jeloader-arm64-linux-20261218-a55224.tar.gz
cd jeloader-arm64-linux-20261218-a55224
```

### 1. 离线分析游戏结构
```sh
python3 tools/rudroid_sdk.py inspect /path/to/unpacked/gamedata --output ./analysis
```
产出 `game.json`、`assemblies.json`、`classes.json`、`methods.json`、`fields.json`、`capabilities.json`。在无 Python 环境或 ARM64 Linux 掌机侧，也可使用独立 Rust CLI `rudroid-unity-tools`（[crates/project/unity_tools/README.md](../crates/project/unity_tools/README.md)，通过 `bash crates/scripts/docker-rust.sh unity-tools` 单独构建）执行同构的 `apk inspect|extract`、`inspect` 与 `plugin-check`。

### 2. 编写微调规则或调研脚本
- 纯静态高频微调（**无需部署 `plugin_lua`**）：参考 [examples/l1_rules.toml](examples/l1_rules.toml)
- 快速脚本调研（在 `host.toml` 加 `[lua_plugin] script = "adapt.lua"`）：参考 [examples/l1_l2_adapt.lua](examples/l1_l2_adapt.lua)，LuaLS 类型声明见 [types/rudroid.lua](types/rudroid.lua)。

### 3. 离线静态校验（上真机前秒级排错）
```sh
python3 tools/rudroid_sdk.py plugin check ./adapt.lua --analysis ./analysis
```
自动检查语法、沙箱禁用接口、类/方法/`argc`/字段名是否真实存在于 `global-metadata.dat` 中。

### 4. 一键组装上机目录（开发带 Lua / 正式去 Lua）
```sh
# 调研阶段：带可选 libplugin_lua.so（按游戏 Unity 版本选 2021_3 / 2022_3 / 6）
python3 tools/rudroid_sdk.py stage --kit ./kit --unity 6 --with-lua --out ./device-run

# 验证稳定、正式交付时：去掉 --with-lua（零 Lua 体积与运行时开销）
python3 tools/rudroid_sdk.py stage --kit ./kit --unity 6 --out ./device-release
```

### 5. 真机只读性能对照
```sh
python3 tools/rudroid_sdk.py profile --transport adb --endpoint "$SERIAL" --duration 10 --output ./prof
```
确认实屏、输入、音频、存档与内存帧率无回归后，可将稳定逻辑留作纯 TOML L1 规则或沉淀回 Rust 代码。
