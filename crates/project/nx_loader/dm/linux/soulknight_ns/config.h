// The original NPDM requests a 39-bit VA layout and 16 MiB system resources.
#pragma once
#define DM_LINUX_WIDE_ALIAS 1
#define DM_SYSTEM_RESOURCE_BYTES 0x1000000
// Unity's static thread stacks in the main module's data need anonymous RW
// pages for the original SDK's MapMemory. Map only the prefix before DATA_OFF.
#define DM_LINUX_MODULE_ANONYMOUS_DATA 1
// Unity borrows many mostly empty 1 MiB stacks and an 8 MiB main stack.
#define DM_LINUX_SPARSE_STACK_COPY 1
// Row-streamed captures reserve 4 MiB after their checked readback allocation.
#define DM_OPTIONAL_HEADROOM_MIB 4
