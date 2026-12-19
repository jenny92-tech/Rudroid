#!/usr/bin/env bash
# Sole Rust Docker entry: reuses the fixed image and caches, separates test
# artifacts from production release builds, and auto-cleans ephemeral containers.
set -euo pipefail

usage() {
    echo 'Usage: bash crates/scripts/docker-rust.sh {build|test|check|evdev|keyboard|proc-memory-asm|handheld-memory|web-config|unity-tools} [--release | --debug] [--diag-probes] [--sdl | --vulkan | --portable-wayland | --malisx2 [--driver-only]] [-- <cargo args>] (default: Release)' >&2
    exit 2
}
[ "$#" -gt 0 ] || usage
action="$1"; shift
case "$action" in evdev|keyboard|proc-memory-asm|handheld-memory|web-config|unity-tools) [ "$#" = 0 ] || usage ;; esac
case "$action" in build|test|check|evdev|keyboard|proc-memory-asm|handheld-memory|web-config|unity-tools) ;; *) usage ;; esac
args=(--locked)
features=''
sdl=0
vulkan=0
diag_probes=0
portable_wayland=0
malisx2=0
driver_only=0
release=1
profile=''
extra=()
while [ "$#" -gt 0 ]; do
    case "$1" in
        --release) [ "$profile" != debug ] || usage; profile=release; release=1 ;;
        --debug) [ "$profile" != release ] || usage; profile=debug; release=0 ;;
        --sdl) sdl=1 ;;
        --diag-probes) diag_probes=1; sdl=1 ;;
        --vulkan) vulkan=1; sdl=1 ;;
        --portable-wayland) portable_wayland=1; vulkan=1; sdl=1 ;;
        --malisx2) malisx2=1; vulkan=1; sdl=1 ;;
        --driver-only) driver_only=1 ;;
        --) shift; extra=("$@"); break ;;
        *) usage ;;
    esac
    shift
done
[ "$release" = 0 ] || args+=(--release)
[ "$portable_wayland" = 0 ] || [ "$action" = build ] || usage
[ "$malisx2" = 0 ] || { [ "$action" = build ] && [ "$release" = 1 ]; } || usage
if [ "$driver_only" = 1 ]; then
    [ "$malisx2" = 1 ] && [ "$portable_wayland" = 0 ] || usage
    # A generic ICD needs neither Cargo capabilities nor the Rudroid WSI build.
    vulkan=0
    sdl=0
fi
if [ "$sdl" = 1 ]; then features='rudroid-linux-sdl-runtime/sdl'; fi
if [ "$vulkan" = 1 ]; then features+=',rudroid-linux-sdl-runtime/vulkan'; fi
if [ "$diag_probes" = 1 ]; then
    [ "$driver_only" = 0 ] || usage
    features+=',rudroid-linux-sdl-runtime/diag-probes,rudroid-unity-player-lifecycle/diag-probes'
    # Nested single-profile builds must replay the linked lifecycle feature.
    for unity_profile in 2021-3 2022-3 6; do
        features+=",rudroid-unity-profile-${unity_profile}/diag-probes"
    done
fi
# Targeted check/test (-p/--package) narrows the workspace; build stays kit-wide.
scoped=0
for arg in "${extra[@]+"${extra[@]}"}"; do
    case "$arg" in
        -p|--package|--package=*) scoped=1 ;;
        -F|-F*|--features|--features=*|--all-features|--no-default-features)
            echo "docker-rust.sh: pass feature modes via wrapper flags (--sdl/--vulkan/--diag-probes), not after '--'." >&2
            exit 2
            ;;
    esac
done
[ "$action" != build ] || [ "${#extra[@]}" -eq 0 ] || usage
[ "$scoped" = 1 ] || args=(--workspace "${args[@]}")
[ -z "$features" ] || args+=(--features "$features")
root="$(cd "$(dirname "$0")/../.." && pwd)"
game_options=()
if [ "$driver_only" = 0 ] && [ -n "${RUDROID_VAMPIRE_GAME_DIR:-}" ]; then
    [ -d "$RUDROID_VAMPIRE_GAME_DIR" ] || { echo 'RUDROID_VAMPIRE_GAME_DIR must be an existing game-data directory.' >&2; exit 2; }
    game_dir="$(cd "$RUDROID_VAMPIRE_GAME_DIR" && pwd -P)"
    # Original game files stay outside the source repository and remain read-only.
    game_options=(--mount "type=bind,src=$game_dir,dst=/game-data/vampire-survivors,readonly" \
        -e RUDROID_VAMPIRE_GAME_DIR=/game-data/vampire-survivors)
fi
image='rudroid-rust-gles:20260917'
# No pull/build fallback: a missing image must never start another toolchain build.
if ! platform="$(docker image inspect "$image" --format '{{.Os}}/{{.Architecture}}')"; then
    echo "Required local image missing: $image. See BUILD-DOCKER.md." >&2
    exit 1
fi
[ "$platform" = linux/arm64 ] || { echo "Wrong image platform: $platform" >&2; exit 1; }
cache="$root/crates/target/docker-linux-arm64"
mkdir -p "$cache/target" "$cache/cargo"
network_options=()
if [ "$vulkan" = 1 ]; then
    python3 "$root/crates/scripts/vulkan-input.py" --cache "$cache/target/native-inputs/vulkan-wsi"
    network_options=(--network=none -e CARGO_NET_OFFLINE=true)
fi
if [ "$portable_wayland" = 1 ]; then
    python3 "$root/crates/scripts/wayland-input.py" --cache "$cache/target/native-inputs/portable-wayland"
    network_options=(--network=none -e CARGO_NET_OFFLINE=true)
fi
if [ "$malisx2" = 1 ]; then
    python3 "$root/crates/scripts/malisx2-input.py" --cache "$cache/target/native-inputs/malisx2"
    network_options=(--network=none -e CARGO_NET_OFFLINE=true)
fi
# Mesa's cache must not fall back to /root/.cache on the read-only root.
# Reuse the existing writable target mount; no new volume or container layer.
mkdir -p "$cache/target/mesa-shader-cache"
target_dir='/work/crates/target'
extra_mounts=()
if [ "$action" = test ]; then
    # Isolate cargo test outputs so dev-dependency feature unification never
    # pollutes production target/release cdylibs.
    mkdir -p "$cache/target/test"
    target_dir='/work/crates/target/test'
    if [ "$vulkan" = 1 ]; then
        mkdir -p "$cache/target/test/native-inputs"
        extra_mounts+=(--mount "type=bind,src=$cache/target/native-inputs,dst=/work/crates/target/test/native-inputs,readonly")
    fi
fi
command=(cargo "$action")
if [ "$action" = build ] && [ "$vulkan" = 1 ]; then command=(bash scripts/kit-postbuild.sh --vulkan); fi
if [ "$driver_only" = 1 ]; then command=(bash scripts/kit-postbuild.sh --driver-only); args=(); fi
display=0
if [ "$action" = test ] && [ "$sdl" = 1 ]; then
    # Keep the display server stable while lifecycle tests close their last
    # client and immediately create another SDL session in the same process.
    command=(xvfb-run -a -e /dev/stderr -s '-screen 0 1280x1024x24 -noreset' "${command[@]}")
    display=1
fi
if [ "$action" = keyboard ]; then
    command=(sh -ec 'dir=capability/linux/soft_keyboard
        rustc --edition=2021 --test "$dir/model.rs" -o /tmp/check
        /tmp/check
        rustc --edition=2021 "$dir/emit.rs" -o /tmp/emit && /tmp/emit')
    args=()
fi
if [ "$action" = evdev ]; then
    command=(sh capability/linux/evdev/build.sh /work/crates/target/evdev)
    args=()
fi
if [ "$action" = proc-memory-asm ]; then
    command=(sh capability/linux/proc_memory/emit.sh /work/crates/target/nx_meminfo.S)
    args=()
fi
if [ "$action" = web-config ]; then
    command=(cargo build --locked --release -p rudroid-unity-web-config)
    args=()
fi
if [ "$action" = handheld-memory ]; then
    command=(cargo build --locked --release -p rudroid-linux-proc-memory --example handheld-memory)
    args=()
fi
if [ "$action" = unity-tools ]; then
    # Independent CLI workspace: isolated target dir so offline tool builds never mix with runtime kits.
    mkdir -p "$cache/target/unity-tools"
    target_dir='/work/crates/target/unity-tools'
    network_options=(--network=none -e CARGO_NET_OFFLINE=true)
    command=(sh -ec 'cargo test --manifest-path project/unity_tools/Cargo.toml --locked --offline && cargo build --manifest-path project/unity_tools/Cargo.toml --locked --offline --release')
    args=()
fi
host_cpus=$(nproc 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null || echo 4)
default_cpus=$((host_cpus < 4 ? host_cpus : 4))
cpus="${RUDROID_DOCKER_CPUS:-$default_cpus}"
name="rudroid-rust-$$"
status=0
docker run --init --rm --pull=never --name "$name" --platform linux/arm64 \
    --read-only --tmpfs /tmp:rw,exec,size=1g --cpus="$cpus" --memory=4g \
    --mount "type=bind,src=$root,dst=/work,readonly" \
    --mount "type=bind,src=$cache/target,dst=/work/crates/target" \
    --mount "type=bind,src=$cache/cargo,dst=/cargo-cache" \
    "${extra_mounts[@]+"${extra_mounts[@]}"}" \
    -w /work/crates -e "CARGO_TARGET_DIR=$target_dir" \
    -e CARGO_HOME=/cargo-cache -e "CARGO_BUILD_JOBS=$cpus" -e CARGO_INCREMENTAL=0 \
    -e "RUDROID55_DISPLAY=$display" -e LIBGL_ALWAYS_SOFTWARE=1 \
    -e XDG_CACHE_HOME=/work/crates/target/mesa-shader-cache \
    -e MESA_SHADER_CACHE_DIR=/work/crates/target/mesa-shader-cache \
    -e MESA_SHADER_CACHE_MAX_SIZE=32M \
    -e "RUDROID_KIT_FEATURES=${features:+--features $features}" \
    -e "RUDROID_DIAGNOSTICS=${RUDROID_DIAGNOSTICS:-0}" \
    -e "RUDROID_PORTABLE_WAYLAND=$portable_wayland" \
    -e "RUDROID_MALISX2=$malisx2" \
    "${network_options[@]+"${network_options[@]}"}" \
    "${game_options[@]+"${game_options[@]}"}" \
    "$image" "${command[@]}" "${args[@]+"${args[@]}"}" "${extra[@]+"${extra[@]}"}" || status=$?
if [ "$status" = 0 ] && [ "$action" = keyboard ]; then
    cp "$cache/target/soft_keyboard."{lua,h} "$root/crates/capability/linux/soft_keyboard/"
fi
if [ "$status" = 0 ] && [ "$action" = proc-memory-asm ]; then
    cp "$cache/target/nx_meminfo.S" "$root/crates/capability/linux/proc_memory/nx_meminfo.S"
fi
if [ "$status" = 0 ] && [ "$portable_wayland" = 1 ]; then
    rudroid_client_profile=debug
    [ "$release" = 0 ] || rudroid_client_profile=release
    python3 "$root/crates/scripts/wayland-input.py" --runtime "$cache/target/$rudroid_client_profile/portable-wayland" || status=$?
fi
exit "$status"
