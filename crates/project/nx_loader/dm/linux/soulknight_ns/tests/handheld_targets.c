/* Synthetic window identity, NVN layout and crop checks. */
#include "../handheld_targets.h"
#include <assert.h>
#include <stdio.h>

int main(void) {
    struct soul_resolution size;
    assert(soul_resolution_policy("16:9","480p",1080,&size));
    struct soul_window_extent boot=soul_window_plan("1","0","1",&size);
    assert(boot.width==1280&&boot.height==720);
    assert(!soul_window_plan(NULL,"0","1",&size).width);
    assert(!soul_window_plan("0","0","1",&size).width);
    assert(!soul_window_plan("1","1","1",&size).width);
    assert(!soul_window_plan("1",NULL,"1",&size).width);
    assert(!soul_window_plan("1","0",NULL,&size).width);
    assert(soul_window_contains(boot,0,0,1280,720));
    assert(soul_window_contains(boot,640,360,640,360));
    assert(!soul_window_contains(boot,1,0,1280,720));
    assert(!soul_window_contains(boot,0,1,1280,720));
    assert(!soul_window_contains(boot,0,0,0,0));
    assert(!soul_window_contains(boot,-1,0,640,360));
    assert(!soul_window_contains(boot,1,1,UINT32_MAX,1));
    assert(soul_resolution_policy("16:9",".75",1080,&size));
    struct soul_window_extent balanced=soul_window_plan("1","0","1",&size);
    assert(balanced.width==1440&&balanced.height==810);
    assert(soul_window_contains(balanced,0,0,1280,720));
    assert(soul_window_contains(balanced,0,0,1440,810));
    assert(!soul_window_contains(balanced,0,0,1440,811));
    assert(!soul_window_contains(balanced,1,0,1440,810));
    assert(soul_resolution_policy("4:3","1",768,&size));
    struct soul_window_extent classic=soul_window_plan("1","0","1",&size);
    assert(classic.width==1280&&classic.height==768);
    assert(soul_resolution_policy("16:9","1",1080,&size));
    assert(!soul_window_plan("1","0","1",&size).width);
    size.width=0;
    assert(!soul_window_plan("1","0","1",&size).width);

    tex_t color={.serial=99,.d={.target=NVN_TEXTURE_TARGET_2D,.format=NVN_FORMAT_RGBA8,
        .width=1920,.height=1080,.depth=1,.levels=1,
        .flags=NVN_TEXTURE_FLAGS_DISPLAY|NVN_TEXTURE_FLAGS_COMPRESSIBLE},.L={.layers=1}};
    tex_t depth=color;depth.serial=101;depth.d.format=NVN_FORMAT_DEPTH24_STENCIL8;
    depth.d.flags=NVN_TEXTURE_FLAGS_COMPRESSIBLE;
    p_set_rt rt={.n=1,.color={&color},.depth=&depth,.has_cview={1},.has_dview=1};
    assert(soul_window_pair(&rt,99));
    assert(!soul_window_pair(&rt,0));
    assert(!soul_window_pair(&rt,98));
    rt.n=2;assert(!soul_window_pair(&rt,99));rt.n=1;
    rt.depth=NULL;assert(!soul_window_pair(&rt,99));rt.depth=&depth;
    rt.color[0]=NULL;assert(!soul_window_pair(&rt,99));rt.color[0]=&color;
#define REJECT(field,value) do {tex_t saved=color;color.field=(value); \
        assert(!soul_window_pair(&rt,99));color=saved;} while(0)
    REJECT(d.flags,NVN_TEXTURE_FLAGS_COMPRESSIBLE);
    REJECT(d.format,NVN_FORMAT_DEPTH24_STENCIL8);
    REJECT(d.target,NVN_TEXTURE_TARGET_2D_ARRAY);
    REJECT(d.stride,7680);REJECT(d.pkg_block_h,1);REJECT(has_layout,1);
    REJECT(d.samples,2);REJECT(d.levels,2);REJECT(d.depth,2);REJECT(L.layers,2);
    REJECT(d.width,1280);REJECT(d.height,720);
#undef REJECT
    depth.d.format=NVN_FORMAT_RGBA8;assert(!soul_window_pair(&rt,99));
    puts("handheld targets OK");
}
