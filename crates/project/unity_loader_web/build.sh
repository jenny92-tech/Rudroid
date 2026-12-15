#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=${1:?output directory}
mkdir -p "$out"
cc=${CC:-aarch64-linux-gnu-gcc}
build() {
 "$cc" -std=gnu11 -Wall -Wextra -Werror -O2 "$@" settings.c -ldl "${CJSON_LIB:--l:libcjson.so.1}"
}
build pad.c -o "$out/legacy-pad"
build -shared -fPIC present.c -o "$out/legacy-present.so"
build test.c -o "$out/legacy-test"
