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

本游戏建议固定 680×510，其他内部尺寸可能裁掉原始 UI。Launcher Pack 改比例会清零固定尺寸，需同时核对点击坐标。例如 640×360 容不下模板里的 (350,374)。分辨率必须适合屏幕，修改后重启，包含尺寸变化的一整份更新延迟到下次启动。其余字段由适配器和运行组件分别每 500 ms 检查，画面停止提交时显示设置等待下一帧。运行中配置不合法保留上一份有效值。

旧 UI 没有对应控件的字段使用游戏模板。可用现有 toml merge 接口调整，无需新增解析器。

- `[legacy] scale_mode` 支持 aspect 等比居中、stretch 拉伸、crop 裁切和 original 原尺寸居中。
- `[legacy.bindings]` 支持小写字母、单个数字、up/down/left/right、space、enter、escape、tab、shift、ctrl、alt、none、mouse_mode、mouse1、click:350,374。点击坐标相对于游戏左上角。左摇杆仍由 Unity 原生读取。

## 虚拟鼠标

单击 L1 切换鼠标模式。左摇杆移动，方向键微调，吹米面板 A（东侧）左击、B（南侧）右击，按住 A 可拖动。再次单击 L1 恢复游戏按键，左摇杆按方向键输出。模式键沿用 `[legacy.bindings]` 中的 `BUTTON_L1 = "mouse_mode"`。鼠标模式的左右键按面板位置固定，游戏模式仍使用原映射。模板 `[legacy] mouse_on_start = true` 让启动时显示光标，缺省为 false。

在吹米用 `./legacy-pad --player` 前缀启动整个 Player 命令（包括动态加载器），单独运行的 legacy-pad 不加此前缀。前缀需要 Linux 挂载命名空间权限，仅在 Player 子进程内隐藏 /dev/input，防止 Unity 重复读取按键。隔离失败会退出。此模式用于键鼠游戏，不保留原生模拟轴。

白色黑边箭头的左上角尖端是点击位置。光标在内部游戏坐标移动，显示插件按实际视口换算位置。会话目录中的 cursor 仅传递瞬时位置，随退出清理。

## 接入与验证

在包含 GLES3 头文件、Linux 输入头和目标 libcjson.so.1 的交叉编译环境用 `./build.sh OUTPUT` 构建独立组件。可指定 CC 和 CJSON_LIB。运行端需要 Bash、Python 3.11+ 或 Python 3.10 加 tomli、libX11、libXtst、EGL、GLES3。将 legacy-pad、legacy-present.so、adapt.py 和 session.sh 放在游戏工作目录，首次准备时写入模板，不覆盖用户配置。

1. Bash 加载 `. ./session.sh`，退出清理函数中调用 legacy_cleanup，执行 `legacy_settings "$PORT_TOML" || exit 1`，省略路径时取工作目录 config.toml。执行 legacy_watch。适配器在临时目录生成私有快照，游戏和启动器不写此中间文件。
2. 用 width、height 配置 Weston 和 Player。ARM64 预加载列表中 legacy-present.so 放在 libcrusty.so 之前。XWayland :0 就绪后启动 legacy-pad。结束时停止按键进程并等待，再清理会话。
3. 在本目录执行 `python3 -m unittest test_adapt`。目标机的 legacy-test 使用 tests/runtime.json 作为只读测试夹具和 /tmp 临时文件，验证按键、视口、错误回退和限帧。测试文件无需随正式端口发布。
