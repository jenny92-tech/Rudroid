#pragma once
#include "../../host/hle.h"

#if defined(DM_LINUX_GFX) && defined(DM_LINUX_GAME_94012)
void dm_d2r_dt1_backing_install(module_t *main);
uint32_t dm_d2r_dt1_pool_call(const module_t *main,uint32_t offset,uint32_t original);
#endif
