# 掌机软键盘

公共模型 `model.rs` 定义两张等大的 4×10 字符表、方向循环、操作带宽度、切页落点和 UTF-16 编辑边界。数字符号页左三列是电话式九宫格，末行是 *、0、#，右七列是 28 个标点。L1 切换字母大小写。减号和下划线在字母页，空格在两页的操作带。字母页也保留数字行。

Je Manager 和 Unity 的 L2 直达 1，R1 从字母区直达右侧符号区首行。L1、R1 点击切换。按住 L2 临时直达数字，松开恢复原页与位置。按住 R2 临时大写。左右摇杆轻推单步，持续推快速连移。Y 清空或撤销，X 退格，Select 切换遮挡，Start 提交，B 取消。NS 保留自己的角色名限制与操作区。

在 Rudroid 根目录运行 `bash crates/scripts/docker-rust.sh keyboard` 生成 C 和 Lua 表。NS 包含 `soft_keyboard.h`，把 `soft_keyboard.lua` 同步到 Launcher Pack 的 `_kit/love/` ，同时将 `stick.rs` 同步到 `crates/love-lite/src/`，用 `cmp` 核对。

## Unity 接入

`controller.rs` 处理交互，Unity 的 `player_lifecycle/src/soft_input.rs` 适配 Android KeyEvent 和 UnityPlayer 的 Java 输入回调。SDL 通过宿主服务 `KeyboardOverlay` 接收已遮挡的显示快照，使用 GLES 3 或 Vulkan 的 Wayland 子表面。只在内容变化时重绘，优先用 FreeType 按屏幕大小绘制启动器传入的 PORTKIT_FONT_PATH 字体，关闭键盘时释放。缺少字体或 FreeType 时使用与 NS 共用的位图字形。不支持显示或设置 `soft_input.overlay=false` 时沿用原输入桥。Android NumberPad 和 PhonePad 默认打开数字符号页。

输入范围为可打印 ASCII。已有 Unicode 文本按 UTF-16 边界保留，位图不支持的字形预览显示问号。游戏自绘的键盘或绕过 Unity Java 软输入的文本控件不由此桥接管。

验证入口包括生命周期的 `tests/unit/keyboard.rs`、UnityLoader 的 `tests/native_unity_soft_input.rs`、`status_hud/tests/{gles,wayland}.c` 和 Launcher Pack 的 `console_contract.rs`。
