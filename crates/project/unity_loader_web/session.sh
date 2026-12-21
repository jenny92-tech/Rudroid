# Source from Bash in the game directory before starting Weston.
legacy_settings() {
    local size
    export LEGACY_TOML="${1:-$PWD/config.toml}"
    LEGACY_DIR=$(mktemp -d /tmp/legacy-config.XXXXXX) || return 1
    export LEGACY_CURSOR="$LEGACY_DIR/cursor"
    : > "$LEGACY_CURSOR" || return 1
    size=$(./legacy-pad --size) || return 1
    read -r width height <<< "$size"
}
legacy_cleanup() {
    if [ -n "${LEGACY_DIR:-}" ]; then
        rm -f -- "$LEGACY_CURSOR" "$LEGACY_DIR/ready" 2>/dev/null
        rmdir "$LEGACY_DIR"
    fi
}

# Crusty presents to the desktop when available. Xwayland itself always
# stays on the private compositor and inherits its original runtime dir.
legacy_player_display() {
    unset SDL_VIDEODRIVER
    export XDG_SESSION_TYPE=x11
    if [[ -n $LAUNCHER_HOST_DISPLAY ]]; then
        export XDG_RUNTIME_DIR="$LAUNCHER_HOST_RUNTIME" WAYLAND_DISPLAY=""
        export CRUSTY_WLMODE=1 CRUSTY_WLDISP="$LAUNCHER_HOST_DISPLAY"
    else
        export WAYLAND_DISPLAY=fr2 CRUSTY_WLMODE=0 CRUSTY_WLDISP=fr2
    fi
}

legacy_loader() {
    local preload="$D/legacy-present.so:$G/crusty_glx/libcrusty.so"
    launcher_linux_loader "$D/box64" "$D/glibc" "$G/gl4es_glxpass:$G/crusty_glx:$L" "$preload" || return 1
    player_loader=("$LAUNCHER_LOADER" --library-path "$LAUNCHER_LIBRARY_PATH" --preload "$preload")
    echo "Unity Web: loader=$LAUNCHER_LOADER"
}
