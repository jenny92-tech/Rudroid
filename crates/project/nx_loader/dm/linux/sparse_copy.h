// Preserve demand-zero pages in anonymous module data and guest thread stacks.
#pragma once
#include <stddef.h>
#include <string.h>

/* Both ranges must be readable, disjoint and exclusively owned by the
 * caller. Compare the actual destination, including after stack address
 * reuse. A zero input can still need to overwrite nonzero data. */
static inline void dm_linux_copy_changed_pages(void *dst,const void *src,size_t bytes) {
    unsigned char *out=dst;
    const unsigned char *in=src;
    while(bytes){
        size_t n=bytes<4096?bytes:4096;
        if(memcmp(out,in,n))memcpy(out,in,n);
        out+=n;in+=n;bytes-=n;
    }
}
