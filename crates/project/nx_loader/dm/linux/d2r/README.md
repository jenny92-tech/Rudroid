# D2R on Linux

The Linux Makefile selects this adapter with `GAME_BUILD=90447` (default) or
`94012`. The host entry, SDL input policy, module-map callback, graphics hooks
and 94012 owned-content service live here. The offline preparer compiles
`native_hd_patch.c` against the same selected profile as the runtime.
The menu, panel and native-HD probes require matching module identity and
layout. Keep build-specific offsets and expected instructions with their profile.

The public preparation and installation scripts remain in the parent directory.
Their names, archive paths for the public entry scripts, device manifests and
player profile directories are part of the delivery contract.

## 94012 native BC textures

`DM_LINUX_NATIVE_BC=1` lets the Vulkan backend retain source BC blocks for
ordinary sampled, single-layer 2D textures. The shared [Vulkan format check](../../../../../capability/linux/vulkan_bc/bc_sampling.h)
uses the selected device's per-format filtering, transfer and image limits.
A native driver needs no additional component. The optional [driver shim](../../../../../capability/linux/vulkan_bc/README.md)
is selected separately before startup on verified firmware. If a driver refuses
the first BC image or view, discard the incomplete allocation and retry once
with the decoded format. Out-of-memory and device-loss errors still propagate.

Both paths deswizzle Switch layout. Retaining blocks avoids CPU decoding and
reduces the staged bytes. Direct staging can separately remove the intermediate
copy. It cannot bypass a required decode. Measure scene time and memory with
each switch isolated. Staged bytes alone predict neither.

Native BC images are CPU-owned. Operations that need writable or reinterpreted
backing use the decoded path. A late transition reconstructs the last uploaded
CPU snapshot, preserves dirty generations, and keeps the previous Vulkan
allocation alive with the texture for already recorded work. The device probe
`compressed-upload-probe` checks byte-for-byte GPU readback and this ownership
transition. Texture census output includes cumulative native BC uploads, staged
bytes, and fallback count.

## Vulkan image allocation at first use

`DM_LINUX_DEFER_INITIAL_COLOR_CLEAR=1` defers the first full unsigned
`ClearTexture` of a large, single-mip, single-layer 2D UNORM or UINT8 image.
The Vulkan image receives the latest clear before its first consumer. For a
live image, the same full clear uses `vkCmdClearColorImage` with the original
numeric conversion. The UINT8 path avoids expanding a clear value into a
texture-sized upload buffer. Partial clears still use the ordinary path.

`DM_LINUX_DIRECT_TEXTURE_STAGING=1` deswizzles uploads directly into the
mapped, fence-owned Vulkan transfer buffer when the source representation can
be uploaded as-is. Software-decoded BC and packed depth/stencil uploads still
need their conversion scratch space. The device probe reads back both color
clear formats and an upload with a partial row.

`DM_LINUX_CPU_POOL_TRIM=1` can release resident page interiors of free blocks
in the 94012 guest CPU pool. It checks the reviewed main and SDK allocator
identity and uses the original allocator lock. The guarded pool configuration
also accepts capacities prepared by `prepare_classic_native.py --cpu-pool-mib`.
The engine uses that capacity for its resource cache budget, so it can evict
and reload tiles through its existing paths. Trimming releases only free page
interiors and preserves the configured capacity, block boundaries, and
allocator metadata. Profile cache budgets against scene changes as well as
steady-state residency.

## 94012 selected-character 3D menu

The optional character-only homepage keeps the original selected player and
removes scenery and hidden class preloads. The creation screen retains its
eight class actors. Use the prepared 94012 frontend resources with
`prepare_classic_frontend.py --keep-character --selected-character-only
--fit-handheld-modes --light-creation` and native modules prepared with
`--classic-frontend-resources`. The last frontend root closes before the
classic world resource gate resumes.

With `DM_LINUX_STATIC_MENU=1`, set `DM_LINUX_LIVE_CHARACTER_CREATION=1` for
this preset. It refreshes the selected 3D class and its lighting after input
while reusing the scene between inputs.

The RG VITA Pro g24 3D preset uses `DM_LINUX_GPU_WRITE_WINDOWS=1` and
`DM_LINUX_GPU_WRITE_WINDOW_KB=32768`. A 64 KiB startup binding straddles the
56 MiB boundary of 4 MiB and 8 MiB tiles. A separate cold start also crossed
a 16 MiB boundary during class selection. On the verified 94012 route,
32 MiB fixed tiles cover both cases while keeping buffer ownership stable
through rendering. Uncovered crossings use the dense fallback.

## 94012 classic 2D homepage

The C196 layouts declare eight visible animated portraits at overlapping
coordinates. `prepare_classic_home_layout.py` aligns the portraits in the
same 16:9 slot and moves their wrappers off screen initially. With
`DM_LINUX_CLASSIC_HOME_PREVIEW=1`, the original 94012 character-card update
reveals the preview for the selected record's class. An empty selection keeps
the slot empty. The hook resolves the current wrappers after each update to
handle panel rebuilds. Creation keeps its own eight-class layout.

The source hashes cover all four inherited homepage layouts. Apply the
replacement map from its output directory with `dm/tools/casc_overlay.py`,
using the cumulative installed index as input to retain its existing resource
patches. Put the generated overlay ahead of that index at launch.

## 94012 classic tile file backing

Set `DM_LINUX_DT1_FILE_BACKING` to an existing absolute directory on disk to
enable the 94012 tile backing in the patched runtime. This policy can use the
original CPU pool capacity or a prepared capacity. It stores complete interior
pages of decoded DT1 files in an unlinked file and maps them privately at their
existing guest addresses. Synchronous and asynchronous reads install the
mapping before publishing the ready entry. The file contains at most one arena
of data. A host thread flushes batches so clean pages can leave the file cache.

The original pool mutex protects the free path. Restore anonymous pages before
TLSF merges the block, and restore all live mappings before returning the arena
to its parent allocator. The next owner receives anonymous pages across the
retired range. The `dt1-file-backing-probe` exercises private writes, retirement,
coalesced reuse and a second mapping on the same pages. On a device,
`D2R_DIAGNOSTICS=1` reports mapped, retired and reused pages.

## Vulkan pool window sizes

With `DM_LINUX_POOL_WINDOWS=1`, `DM_LINUX_POOL_WINDOW_KB` sets the alignment
of read windows for CPU-accessible pools. An access that crosses a boundary
can cover several granules. Use `POOL_WINDOW_PROFILE` to check peak backing
during scene entry and residency after fences retire.

GPU-write tiles use `DM_LINUX_GPU_WRITE_WINDOW_KB`. The RG VITA Pro g24
Harrogath profile uses 512 KiB read windows and 4096 KiB GPU-write tiles.
On the same route, 256 KiB read windows increased backing creation and frame
times. Validate window sizes against the access spans and frame times of each
route.

## 94012 render presets

`DM_LINUX_RENDER_PRESET` caps the guest render targets before their first
allocation. Set it to `320p`, `480p`, `720p` or `native`. The native preset
uses the existing 1920×1080 limit. Smaller drawables use their own dimensions.
The guest extent follows the drawable aspect and the fullscreen compositor
surface presents at the panel size. The engine's `DM_LINUX_3D_SCALE` still
controls its separate world targets.

Existing entries can set `DM_LINUX_CLASSIC_720P=1` to select the 720p cap when
they leave the preset unset. On the RG VITA Pro's 1920×1080 drawable, the
320p and 480p presets render at 568×320 and 853×480. The classic game's
letterboxing is visible on the 16:9 output.
