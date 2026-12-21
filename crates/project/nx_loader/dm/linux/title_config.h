// Compile-time Linux profile selection. A standalone capability probe has no title.
#pragma once
#if defined(DM_LINUX_SOULKNIGHT) && defined(DM_LINUX_D2R)
#error Select exactly one Linux title
#elif defined(DM_LINUX_D2R)
#include "d2r/config.h"
#elif defined(DM_LINUX_SOULKNIGHT)
#include "soulknight_ns/config.h"
#endif
