// INPUT: SDL drawable pixels after the compositor applies panel rotation/scaling.
// OUTPUT: One aspect-preserving guest extent within the selected render limit.
// POS: Linux display selection; independent of model names and physical panel order.
#pragma once
#include <stdint.h>

static inline uint64_t dm_linux_display_extent(int width,int height,unsigned max_height) {
    if(width<=0||height<=0)return 0;
    uint64_t w=(unsigned)width,h=(unsigned)height;
    const uint64_t max_h=max_height,max_w=(max_h*16+8)/9;
    if(w>max_w||h>max_h) {
        if(w*max_h>h*max_w){h=h*max_w/w;w=max_w;}
        else {w=w*max_h/h;h=max_h;}
    }
    if(!w||!h)return 0;
    return h<<32|w;
}
