#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=${1:?output directory}
mkdir -p "$out"
cc=${CC:-aarch64-linux-gnu-gcc}
lib=${WEB_CONFIG_LIB:-../../target/docker-linux-arm64/target/release/librudroid_unity_web_config.a}
[ -f "$lib" ] || { echo "Build the web-config archive with docker-rust.sh first" >&2; exit 1; }
build() {
 "$cc" -std=gnu11 -Wall -Wextra -Werror -O2 "$@" settings.c "$lib" -Wl,--exclude-libs,ALL -Wl,--gc-sections -s -ldl -lm -pthread
}
build pad.c -o "$out/legacy-pad"
tmp=$(mktemp -d)
trap 'rm -f "$tmp/frame" "$tmp/brand.S"; rmdir "$tmp"' EXIT
python3 ../../common/startup_brand/render.py "$tmp/frame"
cat > "$tmp/brand.S" <<EOF
.section .rodata
.balign 16
.global rudroid_web_frame
.hidden rudroid_web_frame
rudroid_web_frame:
.incbin "$tmp/frame"
.section .note.GNU-stack,"",%progbits
EOF
hud=../../capability/linux/status_hud
build -shared -fPIC -fvisibility=hidden present.c "$hud/metrics.c" "$hud/status_hud.c" "$hud/gles.c" "$tmp/brand.S" -o "$out/legacy-present.so"
build test.c -o "$out/legacy-test"
