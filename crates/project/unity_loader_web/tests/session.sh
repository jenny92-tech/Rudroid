#!/bin/bash
set -eu
cd "$(dirname "$0")/.."
source ./session.sh
LAUNCHER_HOST_DISPLAY=
LAUNCHER_HOST_RUNTIME=/desktop
legacy_player_display
[[ $CRUSTY_WLMODE == 0 && $CRUSTY_WLDISP == fr2 ]]
LAUNCHER_HOST_DISPLAY=wayland-12
SDL_VIDEODRIVER=wayland
legacy_player_display
[[ $CRUSTY_WLMODE == 1 && $CRUSTY_WLDISP == wayland-12 && -z $WAYLAND_DISPLAY ]]
[[ $XDG_RUNTIME_DIR == /desktop && -z ${SDL_VIDEODRIVER:-} ]]
