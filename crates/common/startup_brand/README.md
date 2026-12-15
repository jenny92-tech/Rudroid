# Rudroid 启动首屏

设计源为 `design.json` 和 `assets/mascot.rgba`。在 Rudroid 根目录运行 `python3 crates/common/startup_brand/export.py PACK_ROOT` 同步生成 Rust 常量及 Launcher Pack 的两份设计输入。加 `--check` 只核对。素材来源见 [assets](assets/README.md)。

Android GLES 在原始验证帧中使用 mod.rs 输出的顶点和内嵌素材。其余显示后端使用 Launcher Pack 在组包时生成的方形首屏，保留各自的显示生命周期。启动时不添加计时等待。Web 使用至少 480×480 的暂存纹理，尺寸不足或读取失败时直接呈现游戏。NX 和 Wine 在启动器交接时显示，绕过启动器的直接执行不触发。Godot 不接入。
