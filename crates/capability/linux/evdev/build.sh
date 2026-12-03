#!/bin/sh
# Build the Linux C ABI for Python and standalone static C consumers.
set -eu
src=$(dirname "$0")/lib.rs
mkdir -p "$1"
set -- "$1" "${2:-both}"
out=$1
case "$2" in
    static) set -- --crate-type staticlib ;;
    both) set -- --crate-type staticlib --crate-type cdylib ;;
    *) exit 2 ;;
esac
rustc --edition=2021 --crate-name rd_evdev -C opt-level=s -C panic=abort "$@" "$src" --out-dir "$out"
if [ -f "$out/librd_evdev.so" ]; then strip --strip-unneeded "$out/librd_evdev.so"; fi
