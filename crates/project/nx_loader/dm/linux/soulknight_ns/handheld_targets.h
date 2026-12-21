/* The 1.2.0 handheld window uses the top left 720p of a dock-sized pair
 * before Unity applies the requested resolution. Keep the NVN descriptors,
 * pool ranges and texture layouts intact, including for CPU readback. */
#pragma once
#include "../../gfx/nvn/nvn_obj.h"
#include "resolution_policy.h"

struct soul_window_extent { uint32_t width,height; };

/* Unity starts at 720p and resizes only after the first 360 presents. A
 * single backing covering both crops avoids a promotion and a second live
 * image. A compact target always has a smaller width, which is also the
 * invariant used by texture_acquire to identify backings needing restore. */
static inline struct soul_window_extent soul_window_plan(const char *enabled,const char *mode,
        const char *low,const struct soul_resolution *size) {
    struct soul_window_extent off={0};
    if(!enabled||strcmp(enabled,"1")||!mode||strcmp(mode,"0")||!low||strcmp(low,"1")||
       size->width<=0||size->height<=0||size->width>=1920||size->height>1080)return off;
    return (struct soul_window_extent){
        size->width>1280?size->width:1280,
        size->height>720?size->height:720
    };
}

static inline int soul_window_contains(struct soul_window_extent limit,int x,int y,uint32_t w,uint32_t h) {
    return x>=0&&y>=0&&w&&h&&(uint64_t)x+w<=limit.width&&
        (uint64_t)y+h<=limit.height;
}

static inline int soul_window_image(const tex_t *t,int format,int flags) {
    return t&&t->serial&&t->d.target==NVN_TEXTURE_TARGET_2D&&t->d.format==format&&
        t->d.flags==flags&&t->d.width==1920&&t->d.height==1080&&t->d.depth==1&&
        t->d.levels==1&&t->L.layers==1&&(t->d.samples==0||t->d.samples==1)&&
        !t->d.stride&&!t->d.pkg_block_h&&!t->has_layout;
}

static inline int soul_window_pair(const p_set_rt *rt,uint64_t window_serial) {
    return window_serial&&rt->n==1&&
        soul_window_image(rt->color[0],NVN_FORMAT_RGBA8,NVN_TEXTURE_FLAGS_DISPLAY|NVN_TEXTURE_FLAGS_COMPRESSIBLE)&&
        rt->color[0]->serial==window_serial&&
        soul_window_image(rt->depth,NVN_FORMAT_DEPTH24_STENCIL8,NVN_TEXTURE_FLAGS_COMPRESSIBLE)&&
        rt->depth->serial!=window_serial;
}
