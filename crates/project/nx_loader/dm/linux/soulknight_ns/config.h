// The original NPDM requests a 39-bit VA layout and 16 MiB system resources.
#pragma once
#define DM_LINUX_WIDE_ALIAS 1
#define DM_SYSTEM_RESOURCE_BYTES 0x1000000
// Row-streamed captures reserve 4 MiB after their checked readback allocation.
#define DM_OPTIONAL_HEADROOM_MIB 4
