#!/usr/bin/env bash
# Optional native post-build steps (Wayland WSI, portable Wayland clients, Mali ICD)
# invoked inside the fixed Docker image by crates/scripts/docker-rust.sh.
set -euo pipefail
export PYTHONDONTWRITEBYTECODE=1

run_malisx2() {
    if [ "${1:-}" = --check-tools ]; then
        python3 scripts/malisx2-input.py --preflight -
        return
    fi
    : "${CARGO_TARGET_DIR:?Run through the fixed docker-rust.sh entry}"
    local inputs="$CARGO_TARGET_DIR/native-inputs/malisx2"
    local objects="$CARGO_TARGET_DIR/native-objects/malisx2"
    local runtime="$CARGO_TARGET_DIR/release/vulkan-malisx2"
    mkdir -p "$objects"
    python3 scripts/malisx2-input.py --preflight "$objects/tools.json"
    python3 scripts/malisx2-input.py --verify "$inputs"
    export CARGO_NET_OFFLINE=true
    # Prevent parent checkout discovery from stamping Rudroid's SHA into this
    # archived upstream tree; the exact source identities live in sources.json.
    export GIT_CEILING_DIRECTORIES="$inputs"
    export LIBCLANG_PATH=/usr/lib/llvm-11/lib
    export MESON_PACKAGE_CACHE_DIR="$inputs"
    if [ -f "$objects/build.ninja" ]; then
        python3 -m mesonbuild.mesonmain setup --reconfigure "$objects" "$inputs/source" \
            --native-file "$objects/python.ini" \
            --buildtype=release --strip -Db_ndebug=true -Dmeasurement=false --wrap-mode=nodownload
    else
        python3 -m mesonbuild.mesonmain setup "$objects" "$inputs/source" \
            --native-file "$objects/python.ini" \
            --buildtype=release --strip -Db_ndebug=true -Dmeasurement=false --wrap-mode=nodownload
    fi
    python3 scripts/malisx2-input.py --check-python-build "$objects"
    ninja -C "$objects" "-j${CARGO_BUILD_JOBS:-2}"
    python3 scripts/malisx2-input.py --check-output "$runtime"
    mkdir -p "$runtime"
    strip --strip-unneeded -o "$runtime/libvulkan_malisx2.so" "$objects/src/libvulkan_malisx2.so"
    python3 scripts/malisx2-input.py --runtime "$runtime" \
        --inputs "$inputs" --build "$objects" --max-glibc 2.33
}

mode="${1:-}"
shift || true
case "$mode" in
    --driver-only)
        [ "$#" = 0 ] || { echo 'kit-postbuild.sh --driver-only takes no extra arguments' >&2; exit 2; }
        run_malisx2
        ;;
    --vulkan)
        if [ "${RUDROID_MALISX2:-0}" = 1 ]; then
            run_malisx2 --check-tools
        fi
        cargo build "$@"
        wsi_profile=debug
        wsi_cargo_profile=()
        wsi_clients=()
        [ "${RUDROID_PORTABLE_WAYLAND:-0}" != 1 ] || wsi_clients=(--portable-wayland)
        for arg in "$@"; do
            if [ "$arg" = --release ]; then
                wsi_profile=release
                wsi_cargo_profile=(--release)
            fi
        done
        python3 scripts/vulkan-input.py --verify "$CARGO_TARGET_DIR/native-inputs/vulkan-wsi"
        cargo run --locked -p rudroid-native-build --bin rudroid-vulkan-wsi-builder \
            "${wsi_cargo_profile[@]+"${wsi_cargo_profile[@]}"}" \
            -- "$CARGO_TARGET_DIR" "$wsi_profile" "${wsi_clients[@]+"${wsi_clients[@]}"}"
        if [ "$wsi_profile" = release ]; then
            python3 scripts/vulkan-input.py --runtime "$CARGO_TARGET_DIR/release/vulkan-wsi"
        fi
        if [ "${RUDROID_MALISX2:-0}" = 1 ]; then
            run_malisx2
        fi
        ;;
    *)
        echo 'Usage: bash scripts/kit-postbuild.sh {--vulkan <cargo args...> | --driver-only}' >&2
        exit 2
        ;;
esac
