#!/bin/sh
# First-party Rudroid source. See the repository LICENSE.
set -eu
if [ "$#" -eq 0 ]; then
    echo "Usage: $0 COMMAND [ARG ...]" >&2
    exit 2
fi

patch_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd -P)
stock_driver=/usr/lib/libmali.so.1.9.0
stock_icd=/usr/share/vulkan/icd.d/rk_vk.json
unset RUDROID_MALI_G24_BC_VERIFIED
readable_component() {
    [ -f "$1" ] && [ -s "$1" ] && [ -r "$1" ]
}

# Loader versions may honour different selectors. Only opt in when every
# supplied selector agrees on the stock ICD and no extra driver was requested.
if [ "${VK_DRIVER_FILES:-$stock_icd}" = "$stock_icd" ] &&
    [ "${VK_ICD_FILENAMES:-$stock_icd}" = "$stock_icd" ] &&
    [ -z "${VK_ADD_DRIVER_FILES:-}${VK_LOADER_DRIVERS_SELECT:-}${VK_LOADER_DRIVERS_DISABLE:-}" ] &&
    readable_component "$patch_dir/librudroid_mali_g24_bc.so" &&
    readable_component "$patch_dir/rudroid_mali_g24_bc.json" &&
    printf '%s  %s\n' d8128b4b7bdc21c5293253a55fb7fc63eecd772a208d2598c5488e4dd523bcfc "$stock_driver" |
        sha256sum -c - >/dev/null 2>&1; then
    VK_DRIVER_FILES=$patch_dir/rudroid_mali_g24_bc.json
    VK_ICD_FILENAMES=$VK_DRIVER_FILES
    RUDROID_MALI_G24_BC_VERIFIED=1
    export VK_DRIVER_FILES VK_ICD_FILENAMES RUDROID_MALI_G24_BC_VERIFIED
fi
exec "$@"
