/* INPUT:  bounded memory/instruction limits and Rust host callback table
 * OUTPUT: sandboxed Lua 5.4.7 VM with zero-leak pcall boundaries and Rudroid module bindings
 * POS:    isolates all Lua C API longjmp paths inside C so Rust frames never unwind across Lua
 */
#define RUDROID_LUA_BRIDGE_IMPL 1
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#if defined(__linux__) && defined(__aarch64__) && defined(__GLIBC__)
/* Pin libm symbols used by Lua to GLIBC_2.17 via --wrap to satisfy the <=2.28 ABI ceiling. */
extern double rudroid_orig_exp(double x);
extern double rudroid_orig_log(double x);
extern double rudroid_orig_log2(double x);
extern double rudroid_orig_pow(double x, double y);
__asm__(".symver rudroid_orig_exp,exp@GLIBC_2.17");
__asm__(".symver rudroid_orig_log,log@GLIBC_2.17");
__asm__(".symver rudroid_orig_log2,log2@GLIBC_2.17");
__asm__(".symver rudroid_orig_pow,pow@GLIBC_2.17");
__attribute__((visibility("hidden"))) double __wrap_exp(double x) { return rudroid_orig_exp(x); }
__attribute__((visibility("hidden"))) double __wrap_log(double x) { return rudroid_orig_log(x); }
__attribute__((visibility("hidden"))) double __wrap_log2(double x) { return rudroid_orig_log2(x); }
__attribute__((visibility("hidden"))) double __wrap_pow(double x, double y) { return rudroid_orig_pow(x, y); }
#endif

#include "lauxlib.h"
#include "lua.h"
#include "lualib.h"

typedef struct RudroidLuaRuleC {
    const char *id;
    const char *assembly;
    const char *ns;
    const char *class_name;
    const char *method;
    int32_t argc;
    int32_t arg;
    const char *mode;
    const char *field_name;
    int64_t field_offset;
    const char *src_field_name;
    int64_t src_field_offset;
    const char *field_type;
    double value;
    double multiplier;
    double expected;
    int32_t has_expected;
    int32_t restore_after_call;
    const char *match_string;
    const char *fallback_string;
    float hfa_values[4];
    int32_t hfa_len;
} RudroidLuaRuleC;

typedef struct RudroidLuaHookC {
    const char *assembly;
    const char *ns;
    const char *class_name;
    const char *method;
    int32_t argc;
    int32_t before;
    int32_t after;
    int32_t func_ref;
} RudroidLuaHookC;

typedef struct RudroidLuaHostCallbacks {
    void *user;
    void (*log_info)(void *user, const char *msg);
    void (*log_error)(void *user, const char *msg);
    int32_t (*set_target_fps)(void *user, uint32_t fps);
    int32_t (*get_target_fps)(void *user, uint32_t *out_fps);
    int32_t (*register_rule)(void *user, const RudroidLuaRuleC *rule, char *err, size_t err_cap);
    int32_t (*register_on_ready)(void *user, int32_t func_ref);
    int32_t (*register_on_scene_loaded)(void *user, int32_t func_ref);
    int32_t (*register_hook)(void *user, const RudroidLuaHookC *hook, char *err, size_t err_cap);
} RudroidLuaHostCallbacks;

typedef struct RudroidLuaVm {
    lua_State *L;
    size_t used_bytes;
    size_t max_bytes;
    int32_t budget_exceeded;
    RudroidLuaHostCallbacks host;
} RudroidLuaVm;

static void *bounded_alloc(void *ud, void *ptr, size_t osize, size_t nsize) {
    RudroidLuaVm *vm = (RudroidLuaVm *)ud;
    size_t old_bytes = (ptr == NULL) ? 0 : osize;
    if (nsize == 0) {
        if (ptr != NULL) {
            if (vm->used_bytes >= old_bytes) {
                vm->used_bytes -= old_bytes;
            } else {
                vm->used_bytes = 0;
            }
            free(ptr);
        }
        return NULL;
    }
    if (nsize > old_bytes) {
        size_t delta = nsize - old_bytes;
        if (delta > vm->max_bytes || vm->used_bytes > vm->max_bytes - delta) {
            return NULL;
        }
    }
    void *next = realloc(ptr, nsize);
    if (next == NULL) {
        return NULL;
    }
    if (nsize >= old_bytes) {
        vm->used_bytes += (nsize - old_bytes);
    } else {
        size_t diff = old_bytes - nsize;
        vm->used_bytes = (vm->used_bytes >= diff) ? (vm->used_bytes - diff) : 0;
    }
    return next;
}

static RudroidLuaVm *get_vm(lua_State *L) {
    void *ud = NULL;
    (void)lua_getallocf(L, &ud);
    return (RudroidLuaVm *)ud;
}

static void instruction_limit_hook(lua_State *L, lua_Debug *ar) {
    (void)ar;
    RudroidLuaVm *vm = get_vm(L);
    if (vm != NULL) {
        vm->budget_exceeded = 1;
    }
    /* Re-arm with count=1 so scripts cannot bypass the budget by catching the error in pcall(). */
    lua_sethook(L, instruction_limit_hook, LUA_MASKCOUNT, 1);
    luaL_error(L, "lua instruction budget exceeded");
}

static void write_err(char *buf, size_t cap, const char *msg) {
    if (buf == NULL || cap == 0) {
        return;
    }
    if (msg == NULL) {
        buf[0] = '\0';
        return;
    }
    size_t len = strlen(msg);
    if (len >= cap) {
        len = cap - 1;
    }
    memcpy(buf, msg, len);
    buf[len] = '\0';
}

/* Read top-of-stack error message without triggering any Lua allocation outside lua_pcall. */
static void write_lua_err_noalloc(lua_State *L, char *buf, size_t cap, const char *fallback) {
    if (lua_gettop(L) > 0 && lua_type(L, -1) == LUA_TSTRING) {
        write_err(buf, cap, lua_tostring(L, -1));
    } else {
        write_err(buf, cap, fallback);
    }
}

/* ---- rudroid.log & print ---- */
static void log_formatted_args(lua_State *L, int is_error) {
    RudroidLuaVm *vm = get_vm(L);
    int n = lua_gettop(L);
    char buf[1024];
    size_t pos = 0;
    for (int i = 1; i <= n && pos + 1 < sizeof(buf); ++i) {
        if (i > 1 && pos + 1 < sizeof(buf)) {
            buf[pos++] = '\t';
        }
        size_t len = 0;
        const char *s = luaL_tolstring(L, i, &len);
        if (s != NULL && len > 0) {
            size_t avail = sizeof(buf) - 1 - pos;
            size_t copy = (len < avail) ? len : avail;
            memcpy(buf + pos, s, copy);
            pos += copy;
        }
        lua_pop(L, 1);
    }
    buf[pos] = '\0';
    if (vm != NULL) {
        if (is_error && vm->host.log_error) {
            vm->host.log_error(vm->host.user, buf);
        } else if (!is_error && vm->host.log_info) {
            vm->host.log_info(vm->host.user, buf);
        }
    }
}

static int l_log_info(lua_State *L) {
    log_formatted_args(L, 0);
    return 0;
}

static int l_log_error(lua_State *L) {
    log_formatted_args(L, 1);
    return 0;
}

/* ---- rudroid.graphics ---- */
static int l_set_target_fps(lua_State *L) {
    RudroidLuaVm *vm = get_vm(L);
    lua_Integer fps = luaL_checkinteger(L, 1);
    if (fps < 0 || fps > 240) {
        return luaL_error(L, "target_fps out of range (0..=240)");
    }
    if (!vm || !vm->host.set_target_fps) {
        lua_pushboolean(L, 0);
        return 1;
    }
    int32_t rc = vm->host.set_target_fps(vm->host.user, (uint32_t)fps);
    lua_pushboolean(L, rc == 0);
    return 1;
}

static int l_get_target_fps(lua_State *L) {
    RudroidLuaVm *vm = get_vm(L);
    uint32_t fps = 0;
    if (vm && vm->host.get_target_fps && vm->host.get_target_fps(vm->host.user, &fps) == 0) {
        lua_pushinteger(L, (lua_Integer)fps);
    } else {
        lua_pushnil(L);
    }
    return 1;
}

/* ---- rudroid.unity ---- */
/* Fetches an optional pure-string table field and KEEPS it anchored on the Lua stack so GC
 * cannot collect the returned pointer before the caller finishes using it. */
static const char *push_opt_str_field(lua_State *L, int idx, const char *key, const char *def) {
    lua_getfield(L, idx, key);
    if (lua_type(L, -1) == LUA_TSTRING) {
        return lua_tostring(L, -1);
    }
    lua_pop(L, 1);
    return def;
}

static int32_t opt_i32_field(lua_State *L, int idx, const char *key, int32_t def) {
    int32_t res = def;
    lua_getfield(L, idx, key);
    if (lua_isinteger(L, -1)) {
        res = (int32_t)lua_tointeger(L, -1);
    } else if (lua_type(L, -1) == LUA_TNUMBER) {
        double v = (double)lua_tonumber(L, -1);
        if (v == (double)(int32_t)v) {
            res = (int32_t)v;
        }
    }
    lua_pop(L, 1);
    return res;
}

static int64_t opt_i64_field(lua_State *L, int idx, const char *key, int64_t def) {
    int64_t res = def;
    lua_getfield(L, idx, key);
    if (lua_isinteger(L, -1)) {
        res = (int64_t)lua_tointeger(L, -1);
    } else if (lua_type(L, -1) == LUA_TNUMBER) {
        double v = (double)lua_tonumber(L, -1);
        if (v == (double)(int64_t)v) {
            res = (int64_t)v;
        }
    }
    lua_pop(L, 1);
    return res;
}

static double opt_f64_field(lua_State *L, int idx, const char *key, double def, int *present) {
    double res = def;
    if (present) {
        *present = 0;
    }
    lua_getfield(L, idx, key);
    if (lua_isnumber(L, -1)) {
        res = (double)lua_tonumber(L, -1);
        if (present) {
            *present = 1;
        }
    } else if (lua_isboolean(L, -1)) {
        res = lua_toboolean(L, -1) ? 1.0 : 0.0;
        if (present) {
            *present = 1;
        }
    }
    lua_pop(L, 1);
    return res;
}

static int32_t opt_bool_field(lua_State *L, int idx, const char *key, int32_t def) {
    int32_t res = def;
    lua_getfield(L, idx, key);
    if (lua_isboolean(L, -1)) {
        res = lua_toboolean(L, -1) ? 1 : 0;
    }
    lua_pop(L, 1);
    return res;
}

static int l_unity_rule(lua_State *L) {
    RudroidLuaVm *vm = get_vm(L);
    luaL_checktype(L, 1, LUA_TTABLE);
    if (!vm || !vm->host.register_rule) {
        return luaL_error(L, "rule host unavailable");
    }
    luaL_checkstack(L, 24, "unity.rule string anchors");
    int base_top = lua_gettop(L);

    RudroidLuaRuleC rule;
    memset(&rule, 0, sizeof(rule));
    rule.id = push_opt_str_field(L, 1, "id", "");
    rule.assembly = push_opt_str_field(L, 1, "assembly", "Assembly-CSharp");
    rule.ns = push_opt_str_field(L, 1, "namespace", "");
    rule.class_name = push_opt_str_field(L, 1, "class", "");
    rule.method = push_opt_str_field(L, 1, "method", "");
    rule.argc = opt_i32_field(L, 1, "argc", 0);
    rule.arg = opt_i32_field(L, 1, "arg", -1);
    rule.field_name = push_opt_str_field(L, 1, "field_name", "");
    rule.field_offset = opt_i64_field(L, 1, "field_offset", -1);
    if (rule.field_name[0] == '\0') {
        /* Allow `field = "name"` OR numeric `field = 0x2c` without coercing numbers to strings. */
        lua_getfield(L, 1, "field");
        if (lua_type(L, -1) == LUA_TSTRING) {
            rule.field_name = lua_tostring(L, -1);
            /* Keep anchored on stack. */
        } else {
            if (rule.field_offset < 0 && lua_isinteger(L, -1)) {
                rule.field_offset = (int64_t)lua_tointeger(L, -1);
            }
            lua_pop(L, 1);
        }
    }
    rule.src_field_name = push_opt_str_field(L, 1, "src_field_name", "");
    rule.src_field_offset = opt_i64_field(L, 1, "src_field_offset", -1);
    rule.field_type = push_opt_str_field(L, 1, "type", "auto");
    rule.match_string = push_opt_str_field(L, 1, "match_string", "");
    rule.fallback_string = push_opt_str_field(L, 1, "fallback_string", "");

    /* Optional HFA float array (`hfa = {0, 0, 1, 1}` or `hfa_values = {...}`). */
    lua_getfield(L, 1, "hfa");
    if (!lua_istable(L, -1)) {
        lua_pop(L, 1);
        lua_getfield(L, 1, "hfa_values");
    }
    if (lua_istable(L, -1)) {
        lua_Integer n = luaL_len(L, -1);
        if (n < 1 || n > 4) {
            lua_settop(L, base_top);
            return luaL_error(L, "hfa table must contain 1..=4 floats");
        }
        for (lua_Integer i = 1; i <= n; ++i) {
            lua_geti(L, -1, i);
            if (!lua_isnumber(L, -1)) {
                lua_settop(L, base_top);
                return luaL_error(L, "hfa values must be numeric");
            }
            rule.hfa_values[i - 1] = (float)lua_tonumber(L, -1);
            lua_pop(L, 1);
            rule.hfa_len = (int32_t)i;
        }
    }
    lua_pop(L, 1);

    int has_val = 0;
    rule.value = opt_f64_field(L, 1, "value", 0.0, &has_val);
    if (!has_val) {
        rule.value = opt_f64_field(L, 1, "setval", 0.0, &has_val);
    }
    int has_mult = 0;
    rule.multiplier = opt_f64_field(L, 1, "mult", 1.0, &has_mult);
    int has_expected = 0;
    rule.expected = opt_f64_field(L, 1, "expected", 0.0, &has_expected);
    rule.has_expected = has_expected;
    rule.restore_after_call = opt_bool_field(L, 1, "restore_after_call", 0);

    const char *mode = push_opt_str_field(L, 1, "mode", "");
    if (mode[0] == '\0') {
        if (rule.hfa_len > 0) {
            mode = "set_hfa";
        } else if (rule.match_string[0] != '\0' && rule.fallback_string[0] != '\0') {
            mode = "string_fallback";
        } else if (rule.field_name[0] != '\0' || rule.field_offset >= 0) {
            if (rule.restore_after_call || rule.has_expected) {
                mode = "temp_override";
            } else if (has_mult && !has_val) {
                mode = "scale";
            } else {
                mode = "freeze";
            }
        } else {
            mode = "trace";
        }
    }
    rule.mode = mode;

    char err[256];
    err[0] = '\0';
    int32_t rc = vm->host.register_rule(vm->host.user, &rule, err, sizeof(err));
    lua_settop(L, base_top);
    if (rc != 0) {
        return luaL_error(L, "unity.rule rejected: %s", err[0] ? err : "invalid rule");
    }
    lua_pushboolean(L, 1);
    return 1;
}

static int l_unity_on_ready(lua_State *L) {
    RudroidLuaVm *vm = get_vm(L);
    luaL_checktype(L, 1, LUA_TFUNCTION);
    if (!vm || !vm->host.register_on_ready) {
        return luaL_error(L, "on_ready host unavailable");
    }
    lua_pushvalue(L, 1);
    int ref_id = luaL_ref(L, LUA_REGISTRYINDEX);
    if (vm->host.register_on_ready(vm->host.user, ref_id) != 0) {
        luaL_unref(L, LUA_REGISTRYINDEX, ref_id);
        return luaL_error(L, "on_ready registration rejected");
    }
    return 0;
}

static int l_unity_on_scene_loaded(lua_State *L) {
    RudroidLuaVm *vm = get_vm(L);
    luaL_checktype(L, 1, LUA_TFUNCTION);
    if (!vm || !vm->host.register_on_scene_loaded) {
        return luaL_error(L, "on_scene_loaded host unavailable");
    }
    lua_pushvalue(L, 1);
    int ref_id = luaL_ref(L, LUA_REGISTRYINDEX);
    if (vm->host.register_on_scene_loaded(vm->host.user, ref_id) != 0) {
        luaL_unref(L, LUA_REGISTRYINDEX, ref_id);
        return luaL_error(L, "on_scene_loaded registration rejected");
    }
    return 0;
}

static int l_unity_hook(lua_State *L) {
    RudroidLuaVm *vm = get_vm(L);
    luaL_checktype(L, 1, LUA_TTABLE);
    luaL_checktype(L, 2, LUA_TFUNCTION);
    if (!vm || !vm->host.register_hook) {
        return luaL_error(L, "unity.hook host unavailable");
    }
    luaL_checkstack(L, 12, "unity.hook string anchors");
    int base_top = lua_gettop(L);

    RudroidLuaHookC hook;
    memset(&hook, 0, sizeof(hook));
    hook.assembly = push_opt_str_field(L, 1, "assembly", "Assembly-CSharp");
    hook.ns = push_opt_str_field(L, 1, "namespace", "");
    hook.class_name = push_opt_str_field(L, 1, "class", "");
    hook.method = push_opt_str_field(L, 1, "method", "");
    hook.argc = opt_i32_field(L, 1, "argc", 0);
    const char *phase = push_opt_str_field(L, 1, "phase", "before");
    if (strcmp(phase, "after") == 0) {
        hook.before = 0;
        hook.after = 1;
    } else if (strcmp(phase, "both") == 0) {
        hook.before = 1;
        hook.after = 1;
    } else {
        hook.before = 1;
        hook.after = 0;
    }
    lua_pushvalue(L, 2);
    hook.func_ref = luaL_ref(L, LUA_REGISTRYINDEX);

    char err[256];
    err[0] = '\0';
    int32_t rc = vm->host.register_hook(vm->host.user, &hook, err, sizeof(err));
    lua_settop(L, base_top);
    if (rc != 0) {
        luaL_unref(L, LUA_REGISTRYINDEX, hook.func_ref);
        return luaL_error(L, "unity.hook rejected: %s", err[0] ? err : "invalid hook");
    }
    lua_pushboolean(L, 1);
    return 1;
}

/* ---- rudroid.xlua (forward-compatible stub) ---- */
static int l_xlua_available(lua_State *L) {
    lua_pushboolean(L, 0);
    return 1;
}

/* ---- Safe allowlisted require() ---- */
static int l_safe_require(lua_State *L) {
    const char *name = luaL_checkstring(L, 1);
    lua_getfield(L, LUA_REGISTRYINDEX, "_RUDROID_MODULES");
    if (lua_istable(L, -1)) {
        lua_getfield(L, -1, name);
        if (!lua_isnil(L, -1)) {
            return 1;
        }
    }
    return luaL_error(L, "module '%s' is not available in rudroid sandbox", name);
}

static void register_builtin_modules(lua_State *L) {
    lua_newtable(L); /* _RUDROID_MODULES */

    /* rudroid.log */
    static const luaL_Reg log_funcs[] = {
        {"info", l_log_info},
        {"error", l_log_error},
        {NULL, NULL},
    };
    luaL_newlib(L, log_funcs);
    lua_setfield(L, -2, "rudroid.log");

    /* rudroid.graphics */
    static const luaL_Reg gfx_funcs[] = {
        {"set_target_fps", l_set_target_fps},
        {"get_target_fps", l_get_target_fps},
        {NULL, NULL},
    };
    luaL_newlib(L, gfx_funcs);
    lua_setfield(L, -2, "rudroid.graphics");

    /* rudroid.unity */
    static const luaL_Reg unity_funcs[] = {
        {"rule", l_unity_rule},
        {"on_ready", l_unity_on_ready},
        {"on_scene_loaded", l_unity_on_scene_loaded},
        {"hook", l_unity_hook},
        {NULL, NULL},
    };
    luaL_newlib(L, unity_funcs);
    lua_setfield(L, -2, "rudroid.unity");

    /* rudroid.xlua */
    static const luaL_Reg xlua_funcs[] = {
        {"available", l_xlua_available},
        {NULL, NULL},
    };
    luaL_newlib(L, xlua_funcs);
    lua_setfield(L, -2, "rudroid.xlua");

    lua_setfield(L, LUA_REGISTRYINDEX, "_RUDROID_MODULES");
    lua_pushcfunction(L, l_safe_require);
    lua_setglobal(L, "require");
}

static void open_sandbox_libs(lua_State *L) {
    luaL_requiref(L, "_G", luaopen_base, 1);
    lua_pop(L, 1);
    /* Strip file/chunk-loading and GC control functions from base. */
    static const char *const blocked[] = {
        "dofile", "loadfile", "load", "collectgarbage", NULL
    };
    for (int i = 0; blocked[i] != NULL; ++i) {
        lua_pushnil(L);
        lua_setglobal(L, blocked[i]);
    }
    luaL_requiref(L, LUA_COLIBNAME, luaopen_coroutine, 1);
    lua_pop(L, 1);
    luaL_requiref(L, LUA_TABLIBNAME, luaopen_table, 1);
    lua_pop(L, 1);
    luaL_requiref(L, LUA_STRLIBNAME, luaopen_string, 1);
    lua_pop(L, 1);
    luaL_requiref(L, LUA_UTF8LIBNAME, luaopen_utf8, 1);
    lua_pop(L, 1);
    luaL_requiref(L, LUA_MATHLIBNAME, luaopen_math, 1);
    lua_pop(L, 1);
    /* Replace global print with host log.info so scripts never spam raw stdout unexpectedly. */
    lua_pushcfunction(L, l_log_info);
    lua_setglobal(L, "print");
    register_builtin_modules(L);
}

/* Safe init executed inside lua_pcall so OOM during stdlib setup never panics. */
static int protected_init(lua_State *L) {
    open_sandbox_libs(L);
    return 0;
}

RudroidLuaVm *rudroid_lua_open(size_t max_bytes, const RudroidLuaHostCallbacks *host) {
    if (max_bytes < 64 * 1024 || host == NULL) {
        return NULL;
    }
    RudroidLuaVm *vm = (RudroidLuaVm *)calloc(1, sizeof(RudroidLuaVm));
    if (vm == NULL) {
        return NULL;
    }
    vm->max_bytes = max_bytes;
    vm->host = *host;
    vm->L = lua_newstate(bounded_alloc, vm);
    if (vm->L == NULL) {
        free(vm);
        return NULL;
    }
    lua_pushcfunction(vm->L, protected_init);
    if (lua_pcall(vm->L, 0, 0, 0) != LUA_OK) {
        lua_close(vm->L);
        free(vm);
        return NULL;
    }
    return vm;
}

void rudroid_lua_close(RudroidLuaVm *vm) {
    if (vm == NULL) {
        return;
    }
    if (vm->L != NULL) {
        lua_close(vm->L);
        vm->L = NULL;
    }
    free(vm);
}

size_t rudroid_lua_used_bytes(const RudroidLuaVm *vm) {
    return (vm != NULL) ? vm->used_bytes : 0;
}

typedef struct ProtectedCallArgs {
    int32_t func_ref;
    const char *scene_name;
    const char *phase_str;
} ProtectedCallArgs;

/* Executes callback lookup, argument table/string allocation, and lua_call strictly inside
 * lua_pcall so OOM never hits Lua's default panic handler (abort). */
static int protected_call_ref(lua_State *L) {
    const ProtectedCallArgs *args = (const ProtectedCallArgs *)lua_touserdata(L, 1);
    lua_rawgeti(L, LUA_REGISTRYINDEX, args->func_ref);
    if (!lua_isfunction(L, -1)) {
        return luaL_error(L, "invalid lua callback ref");
    }
    int nargs = 0;
    if (args->scene_name != NULL) {
        lua_newtable(L);
        lua_pushstring(L, args->scene_name);
        lua_setfield(L, -2, "name");
        nargs = 1;
    } else if (args->phase_str != NULL) {
        lua_pushstring(L, args->phase_str);
        nargs = 1;
    }
    lua_call(L, nargs, 0);
    return 0;
}

int32_t rudroid_lua_run_chunk(
    RudroidLuaVm *vm,
    const char *chunk_name,
    const char *src,
    size_t src_len,
    int32_t max_instructions,
    char *err_buf,
    size_t err_cap
) {
    if (vm == NULL || vm->L == NULL || src == NULL) {
        write_err(err_buf, err_cap, "invalid lua vm or chunk");
        return -1;
    }
    lua_State *L = vm->L;
    int top = lua_gettop(L);
    vm->budget_exceeded = 0;
    int load_rc = luaL_loadbufferx(L, src, src_len, chunk_name ? chunk_name : "plugin.lua", "t");
    if (load_rc != LUA_OK) {
        write_lua_err_noalloc(L, err_buf, err_cap, "lua chunk load failed");
        lua_settop(L, top);
        return -2;
    }
    if (max_instructions > 0) {
        lua_sethook(L, instruction_limit_hook, LUA_MASKCOUNT, (int)max_instructions);
    }
    int call_rc = lua_pcall(L, 0, 0, 0);
    lua_sethook(L, NULL, 0, 0);
    if (call_rc != LUA_OK || vm->budget_exceeded) {
        write_lua_err_noalloc(
            L,
            err_buf,
            err_cap,
            vm->budget_exceeded ? "lua instruction budget exceeded" : "lua execution failed"
        );
        lua_settop(L, top);
        return -3;
    }
    lua_settop(L, top);
    return 0;
}

int32_t rudroid_lua_call_ref(
    RudroidLuaVm *vm,
    int32_t func_ref,
    const char *scene_name,
    const char *phase_str,
    int32_t max_instructions,
    char *err_buf,
    size_t err_cap
) {
    if (vm == NULL || vm->L == NULL) {
        write_err(err_buf, err_cap, "lua vm unavailable");
        return -1;
    }
    lua_State *L = vm->L;
    int top = lua_gettop(L);
    vm->budget_exceeded = 0;
    ProtectedCallArgs args;
    args.func_ref = func_ref;
    args.scene_name = scene_name;
    args.phase_str = phase_str;
    lua_pushcfunction(L, protected_call_ref);
    lua_pushlightuserdata(L, &args);
    if (max_instructions > 0) {
        lua_sethook(L, instruction_limit_hook, LUA_MASKCOUNT, (int)max_instructions);
    }
    int call_rc = lua_pcall(L, 1, 0, 0);
    lua_sethook(L, NULL, 0, 0);
    if (call_rc != LUA_OK || vm->budget_exceeded) {
        write_lua_err_noalloc(
            L,
            err_buf,
            err_cap,
            vm->budget_exceeded ? "lua instruction budget exceeded" : "lua callback failed"
        );
        lua_settop(L, top);
        return -3;
    }
    lua_settop(L, top);
    return 0;
}
