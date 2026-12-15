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
build -shared -fPIC present.c -o "$out/legacy-present.so"
build test.c -o "$out/legacy-test"
