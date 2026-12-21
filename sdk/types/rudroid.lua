---@meta
--- Rudroid Lua 5.4 Sandbox Plugin Type Declarations (LuaLS / EmmyLua)

---@class RudroidRuleSpec
---@field id? string Optional rule identifier for diagnostic logs.
---@field assembly? string Assembly name (default `"Assembly-CSharp"`).
---@field namespace? string Namespace (default `""`).
---@field class string Target IL2CPP class name.
---@field method string Target IL2CPP method name (must be non-generic and unique for `argc`).
---@field argc? integer Parameter count `0..=6` (default `0`).
---@field arg? integer Target object/string argument index (`-1` = `this`/x0, `0..=6` = param index).
---@field mode? "scale"|"freeze"|"force_return"|"trace"|"bypass"|"temp_override"|"string_fallback"|"set_hfa"
---@field hfa? number[] 1..=4 floats for `mode = "set_hfa"` (overrides Vector2/3/4, Color, Rect HFA parameter).
---@field field? string Field name (alias for `field_name`).
---@field field_name? string Field name resolved against IL2CPP metadata.
---@field field_offset? integer Legacy numeric field offset (prefer `field_name`).
---@field src_field_name? string Optional source field name for `freeze`.
---@field src_field_offset? integer Optional legacy source field offset.
---@field type? "auto"|"f32"|"i32"|"bool" Field primitive type (default `"auto"`).
---@field value? number|boolean Value to write or return (alias for `setval`).
---@field mult? number Scale multiplier (for `mode = "scale"`).
---@field expected? number|boolean Optional pre-condition for `temp_override`.
---@field restore_after_call? boolean Restore previous field value after call (unwind-safe).
---@field match_string? string Exact input string to match for `string_fallback`.
---@field fallback_string? string Replacement string when original returns null.

---@class RudroidHookSpec
---@field assembly? string Assembly name (default `"Assembly-CSharp"`).
---@field namespace? string Namespace (default `""`).
---@field class string Target IL2CPP class name.
---@field method string Target IL2CPP method name.
---@field argc? integer Parameter count `0..=6` (default `0`).
---@field phase? "before"|"after"|"both" Callback phase (default `"before"`).

---@class RudroidSceneInfo
---@field name string Loaded scene name passed to `SceneManager.LoadScene`.

---@class RudroidUnityModule
local unity = {}

---Declare a native L1 rule compiled directly into a Rust ARM64 ManagedHookPlan.
---If a script only uses `unity.rule` and `unity.on_ready`, the Lua VM is closed after init (0 runtime overhead).
---@param spec RudroidRuleSpec
---@return boolean
function unity.rule(spec) end

---Register a one-shot callback invoked during `Il2cppReady` before game execution starts.
---@param fn fun()
function unity.on_ready(fn) end

---Register a persistent L2 callback invoked after `SceneManager.LoadScene(string, ...)` on the Unity main thread.
---@param fn fun(scene: RudroidSceneInfo)
function unity.on_scene_loaded(fn) end

---Register a persistent L2 callback on a checked low-frequency IL2CPP method.
---@param spec RudroidHookSpec
---@param fn fun(phase: "before"|"after")
---@return boolean
function unity.hook(spec, fn) end

---@class RudroidGraphicsModule
local graphics = {}

---Dynamically update the Rudroid host frame-rate cap (`0` = uncapped, `1..=240` = capped).
---@param fps integer
---@return boolean
function graphics.set_target_fps(fps) end

---Query the currently active Rudroid host frame-rate cap, or `nil` if unavailable.
---@return integer|nil
function graphics.get_target_fps() end

---@class RudroidLogModule
local log = {}

---@param msg string
function log.info(msg) end

---@param msg string
function log.error(msg) end

---@class RudroidXluaModule
local xlua = {}

---Returns true when a game's native XLua bridge is available (reserved for future P5 bridge).
---@return boolean
function xlua.available() end
