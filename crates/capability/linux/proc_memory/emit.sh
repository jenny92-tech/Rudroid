#!/bin/sh
# INPUT:  Fixed Rust 1.88 ARM64 compiler and MIT proc_memory sources.
# OUTPUT: Reproducible GNU assembler input for the independent C-only NX build.
# POS:    Run through docker-rust.sh proc-memory-asm. Output is outside source.
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
rustc --edition=2021 --crate-name nx_meminfo --crate-type=lib --emit=asm \
    -C opt-level=s -C panic=abort -C target-feature=+reserve-x18 -C codegen-units=1 \
    nx.rs -o "$tmp"
{
    echo '// Generated from MIT Rust proc_memory; see AGENTS.md and LICENSE.'
    sha256sum nx.rs src/lib.rs emit.sh | sed 's|^|// |'
    cat "$tmp"
} > "$1"
