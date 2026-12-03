#!/bin/sh
# INPUT:  A single game test command and the shared probe functions.
# OUTPUT: A bounded provider action, TSV inventory or media receipt.
# POS:    Standalone game testing entry streamed by the controller.
set -eu
cmd=${1:-}
[ "$#" -gt 0 ] && shift
case "$cmd" in
    device-facts) device_facts "$@" ;;
    capabilities) game_capabilities ;;
    touch) game_touch "$@" ;;
    record) game_record "$@" ;;
    clip) game_clip "$@" ;;
    input) cmd_input "$@" ;;
    input-info) cmd_input_info "$@" ;;
    input-watch) cmd_input_watch "$@" ;;
    input-start) cmd_input_start "$@" ;;
    input-stop) cmd_input_stop "$@" ;;
    capture) cmd_capture "$@" ;;
    render-info) cmd_render_info "$@" ;;
    cleanup-temp) cmd_cleanup_temp "$@" ;;
    *) echo "unsupported game test command" >&2; exit 64 ;;
esac
