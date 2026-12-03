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
