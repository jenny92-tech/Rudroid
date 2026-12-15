# Source from Bash in the game directory before starting Weston.
legacy_settings() {
    local size
    export LEGACY_TOML="${1:-$PWD/config.toml}"
    LEGACY_DIR=$(mktemp -d /tmp/legacy-config.XXXXXX) || return 1
    export LEGACY_CURSOR="$LEGACY_DIR/cursor"
    : > "$LEGACY_CURSOR" || return 1
    export LEGACY_SETTINGS="$LEGACY_DIR/runtime.json"
    python3 ./adapt.py "$LEGACY_TOML" "$LEGACY_SETTINGS" || return 1
    size=$(./legacy-pad --size) || return 1
    read -r width height <<< "$size"
}
legacy_watch() {
    python3 ./adapt.py "$LEGACY_TOML" "$LEGACY_SETTINGS" --watch &
    settings_pid=$!
}
legacy_cleanup() {
    if [ -n "${settings_pid:-}" ]; then
        kill "$settings_pid" 2>/dev/null
        wait "$settings_pid" 2>/dev/null
    fi
    if [ -n "${LEGACY_DIR:-}" ]; then
        unlink "$LEGACY_CURSOR" 2>/dev/null
        unlink "$LEGACY_SETTINGS" 2>/dev/null
        unlink "$LEGACY_DIR/runtime.new" 2>/dev/null
        rmdir "$LEGACY_DIR"
    fi
}
