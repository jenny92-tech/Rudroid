# Rudroid 启动首屏

设计源为 `design.json` 和 `assets/mascot.rgba`。在 Rudroid 根目录运行 `python3 crates/common/startup_brand/export.py PACK_ROOT` 同步 Rust 常量、Launcher Pack 的设计输入和离线渲染器。加 `--check` 只核对。素材来源见 [assets](assets/README.md)。

Android GLES 使用 mod.rs 的内嵌素材。Web 构建时由 Python 3 生成同一设计的 480×480 首屏，链接进 legacy-present.so 的只读段，暂存纹理过小或 GL 状态不安全时不覆盖游戏帧。Launcher Pack 将 NX 和 Wine 首屏分别编入现有 portkit-launcher 和 Wine 专用的 librd_evdev.so，见 _kit/artwork/README.md。三者均不再读取玩家目录下的首屏图片。启动时不添加等待。NX 和 Wine 的显示时机仍由启动器控制。Godot 不接入。
