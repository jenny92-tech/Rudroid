# Unity Loader Web

用于在 Linux 掌机上运行旧版 Unity Web Player（`.unity3d`）游戏。当前模块负责 Linux Player 的输入、画面呈现和配置适配，不支持 WebGL 构建。

TrimUI Box64 / XWayland / GL4ES / Crusty 实验路径。启动器沿用 [config.toml](config.toml) 和现有 Unity 配置编辑器。无需额外的玩家设置文件。

| Launcher Pack 写入 | Linux Player 读取方式 |
|---|---|
| `[input.remap]` 的 a/b/x/y | 先取 BUTTON_A 等逻辑按钮，再从 `[legacy.bindings]` 查游戏键。默认 A/B 都跳跃，X/Y 都确认，组内互换动作相同。 |
| `[input.dpad_remap]` 的 up/down/left/right | 先按 Rudroid 方向别名转换，再读 `[input.remap]` 的 dpup/dpdown/dpleft/dpright。逻辑方向使用 DPAD_UP 等名称。 |
| `[input.remap]` 的 start/select/leftshoulder/rightshoulder | back/l1/r1 优先于 select/leftshoulder/rightshoulder。支持 KEYCODE_ 前缀。没有对应游戏绑定的逻辑键不触发动作。 |
| `[unity] target_fps` | 0 不加限制，1–240 为提交帧率上限。 |
| `[gpu] renderWidth/renderHeight` | 正整数对用作内部尺寸，均为零时按 `[device] displayWidth/displayHeight` 乘 `renderScalePercent`（50、75、100）取整。实际输出以 EGL 表面为准。 |
| `[gpu] renderScaleSharp` | true 或非零整数使用最近邻，false 或 0 使用线性过滤。省略时与 Launcher Pack 一样默认 true。 |

本游戏建议固定 680×510，其他内部尺寸可能裁掉原始 UI。Launcher Pack 改比例会清零固定尺寸，需同时核对点击坐标。例如 640×360 容不下模板里的 (350,374)。分辨率必须适合屏幕，修改后重启，包含尺寸变化的一整份更新延迟到下次启动。其余字段由按键和显示组件分别每 500 ms 检查，画面停止提交时显示设置等待下一帧。运行中配置不合法保留上一份有效值。

旧 UI 没有对应控件的字段使用游戏模板。可用现有 toml merge 接口调整，无需新增解析器。

- `[legacy] scale_mode` 支持 aspect 等比居中、stretch 拉伸、crop 裁切和 original 原尺寸居中。
- `[legacy.bindings]` 支持小写字母、单个数字、up/down/left/right、space、enter、escape、tab、shift、ctrl、alt、none、mouse_mode、mouse1、click:350,374。点击坐标相对于游戏左上角。左摇杆仍由 Unity 原生读取。

## 虚拟鼠标

单击 L1 切换鼠标模式。左摇杆移动，方向键微调，吹米面板 A（东侧）左击、B（南侧）右击，按住 A 可拖动。再次单击 L1 恢复游戏按键，左摇杆按方向键输出。模式键沿用 `[legacy.bindings]` 中的 `BUTTON_L1 = "mouse_mode"`。鼠标模式的左右键按面板位置固定，游戏模式仍使用原映射。模板 `[legacy] mouse_on_start = true` 让启动时显示光标，缺省为 false。

在吹米用 `./legacy-pad --player` 前缀启动整个 Player 命令（包括动态加载器），单独运行的 legacy-pad 不加此前缀。前缀需要 Linux 挂载命名空间权限，仅在 Player 子进程内隐藏 /dev/input，防止 Unity 重复读取按键。隔离失败会退出。此模式用于键鼠游戏，不保留原生模拟轴。

白色黑边箭头的左上角尖端是点击位置。光标在内部游戏坐标移动，显示插件按实际视口换算位置。会话目录中的 cursor 仅传递瞬时位置，随退出清理。

## 接入与验证

按键与显示组件静态链接 rudroid-host-config。每个进程自行检查 TOML 内容，校验通过后整体替换设置，无需转换进程。临时目录只传递鼠标状态及存放会话文件。

1. 在 Rudroid 根目录运行 `bash crates/scripts/docker-rust.sh web-config`。在此目录使用含 GLES3 和 Linux 输入头的 ARM64 编译环境运行 `sh build.sh OUTPUT`。可用 CC 选择编译器，用 WEB_CONFIG_LIB 指定上一步生成的 librudroid_unity_web_config.a。
2. 一起部署 legacy-pad、legacy-present.so 和 session.sh。配套使用 Launcher Pack 的 launcher_platform.sh、launcher_linux.sh、launcher_weston.sh，先调用 launcher_linux_desktop 保存宿主会话。Bash 加载 `. ./session.sh`，执行 `legacy_settings "$PORT_TOML" || exit 1`，省略路径时取当前目录 config.toml。用 width、height 设置 Weston 和 Player。预加载时 legacy-present.so 排在 libcrusty.so 前面。Weston 分配显示号后启动 legacy-pad，等待其完成 XOpenDisplay 再启动 Player。退出时停止两个进程，再调用 legacy_cleanup。
3. 执行 `bash crates/scripts/docker-rust.sh test --release -- -p rudroid-unity-web-config`。在目标机单独的测试目录放入 config.toml 模板和 legacy-test，执行 ./legacy-test，验证调整按键、画面、帧率及非法输入回退。测试使用临时文件，不修改用户设置。

## 启动兼容性

- 先保存有效的桌面 Wayland 会话，再启动独立 Weston。从本次 west.log 提取 DISPLAY，按键进程实际连接 X11 后才启动 Player。返回 2 表示没有可用手柄，5 表示显示连接或就绪通知失败。LEGACY_JOYSTICK 可显式指定 joydev 节点，缺省按按键能力枚举，优先虚拟手柄，忽略运动传感器。
- 用加载器的 --list 检查带预加载插件的 Box64。优先系统加载器，失败后尝试私有 glibc，不改系统库。运行中延迟加载的库仍需实机验证。
- 有宿主 Wayland 时交给 Crusty 桌面模式。Sway 仅对本次 Player PID 和窗口标题同时匹配的窗口请求全屏和焦点，退出后由合成器管理焦点。保留游戏坐标，按实际 EGL 表面绘制。
- 在本目录运行 bash tests/session.sh 测试 Crusty 环境。显示编号、桌面探测与加载器测试见 Launcher Pack 的 tests/test_launcher_linux.sh。Linux joydev 选择器见 ../../capability/linux/joydev/joydev.h，调用方传入可选路径并负责关闭返回的文件描述符。RG353VS 的原始成功记录来自外部手动适配，不能替代本包真机验收。
