#!/bin/sh
# Build a private AArch64 decoder without a dependency on host libav SONAMEs.
# The input tarball is a signed unmodified upstream release, not checked in.
set -eu
test "$#" = 2 || { echo "usage: $0 /path/to/ffmpeg-6.1.7.tar.xz NEW_OUTPUT_DIR" >&2; exit 2; }
archive=$(realpath "$1")
expected=bda602e66efa78163a8c6d3280b984f75e680d6fe4d521761fa8d72c816e2e08
printf '%s  %s\n' "$expected" "$archive" | sha256sum -c -
mkdir "$2"
out=$(realpath "$2")
src=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
tmp=$(mktemp -d /tmp/rd-media.XXXXXXXX)
trap 'rm -rf -- "$tmp"' EXIT
cd "$tmp"
tar -xJf "$archive" --strip-components=1
./configure --disable-autodetect --disable-everything --disable-programs \
    --disable-doc --disable-debug --disable-network --disable-shared --enable-static \
    --disable-avdevice --disable-avfilter --disable-postproc --disable-swscale \
    --disable-swresample --enable-pic --enable-small --disable-gpl --disable-nonfree \
    --enable-demuxer=mov --enable-decoder=h264,aac --enable-parser=h264,aac \
    --extra-cflags='-ffunction-sections -fdata-sections' --disable-runtime-cpudetect
make -j"${JOBS:-3}" libavformat/libavformat.a libavcodec/libavcodec.a libavutil/libavutil.a
mkdir "$out/media" "$out/relink"
cp COPYING.LGPLv2.1 LICENSE.md config.h "$out/relink/"
cc -DPRIVATE_FFMPEG -O2 -Wall -Wextra -Werror -std=c11 -fPIC -I. -c "$src/decoder.c" -o "$out/relink/decoder.o"
cc -O2 -fPIC -c "$src/libm_compat.c" -o "$out/relink/libm_compat.o"
cc -shared -Wl,--wrap=exp,--wrap=exp2,--wrap=log,--wrap=pow -Wl,-z,defs,--exclude-libs,ALL,--gc-sections -o "$out/media/decoder.so" \
    "$out/relink/decoder.o" "$out/relink/libm_compat.o" libavformat/libavformat.a libavcodec/libavcodec.a libavutil/libavutil.a -lm -pthread
make -C "$src" OUT="$out/media" "$out/media/plugin.so" "$out/media/libmediandk.so" "$out/media/decode-test"
strip --strip-unneeded "$out"/media/*.so
for so in "$out"/media/*.so; do
    readelf -h "$so" | grep -q 'Machine:.*AArch64'
    deps=$(readelf -d "$so")
    if echo "$deps" | grep NEEDED | grep -Ev '\[lib(c|pthread|dl|m)\.so\.[0-9]+\]'; then
        echo "Unexpected shared library dependency in $so" >&2
        exit 1
    fi
done
