// D2R's historical DM_ROOT-relative resource location and graphics options.
#pragma once
#define DM_ROMFS_FALLBACK "data/switch/3.3.94012/Update/RomFS"
#define DM_CLASSIC_RENDER_PROFILE 1
#if defined(DM_LINUX_GFX) && defined(DM_LINUX_GAME_94012)
int dm_d2r_raw_baselines_allowed(unsigned budget);
#define DM_TITLE_AFTER_ALLOCATE dm_d2r_cpu_pool_after_allocate
#endif
