-- 快速适配/调研插件示例（需在 host.toml 中启用 `[lua_plugin] script = "adapt.lua"` 并部署可选 `libplugin_lua.so`）
-- 若注释掉 `unity.on_scene_loaded`，脚本将退化为纯 L1 模式：初始化安装原生规则后立即释放 Lua VM（运行期 0 字节开销）。

local unity = require("rudroid.unity")
local graphics = require("rudroid.graphics")
local log = require("rudroid.log")

unity.on_ready(function()
    log.info("adaptation script ready")
    graphics.set_target_fps(60)
end)

-- L1 高频规则：直接编译为原生 Rust ManagedHookPlan 执行
unity.rule {
    namespace = "UnityStandardAssets.ImageEffects",
    class = "BloomOptimized",
    method = "OnRenderImage",
    argc = 2,
    field = "blurIterations",
    expected = 2,
    value = 1,
    restore_after_call = true,
}

unity.rule {
    assembly = "UnityEngine.CoreModule",
    namespace = "UnityEngine",
    class = "Shader",
    method = "Find",
    argc = 1,
    arg = 0,
    match_string = "Hidden/Internal-Colored",
    fallback_string = "Sprites/Default",
}

-- L1 HFA 结构体参数覆写（支持 Vector2/3/4、Color、Rect）
unity.rule {
    assembly = "UnityEngine.CoreModule",
    namespace = "UnityEngine",
    class = "Camera",
    method = "set_rect",
    argc = 1,
    hfa = { 0.0, 0.0, 1.0, 1.0 },
}

-- L2 低频事件：按场景动态切换帧率上限
unity.on_scene_loaded(function(scene)
    if scene.name == "MainMenu" then
        graphics.set_target_fps(30)
    else
        graphics.set_target_fps(60)
    end
end)
