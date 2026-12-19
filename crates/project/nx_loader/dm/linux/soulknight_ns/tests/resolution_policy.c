#include "../resolution_policy.h"
#include "../aspect_policy.h"
#include <assert.h>
#include <stdio.h>
int main(void){
    static const struct {
        int panel;const char *aspect,*scale;int w,h;
    } cases[]={
        {1080,"16:9","480p",854,480},{1080,"16:9",".5",960,540},
        {1080,"16:9",".75",1440,810},{1080,"16:9","1",1920,1080},
        {720,"16:9","0.5",640,360},{720,"16:9","480p",854,480},
        {720,"16:9","0.75",960,540},{720,"16:9","1.0",1280,720},
        {480,"4:3",".5",320,240},{480,"4:3",".75",480,360},
        {480,"4:3","1",640,480},{480,"4:3","480p",640,480},
        {360,"16:9","480p",640,360},{544,"16:9",".75",726,408},
        {768,"4:3","1",1024,768},{960,"4:3",".5",640,480},
        {1440,"16:9",".75",1440,810},{2160,NULL,NULL,1920,1080}
    };
    struct soul_resolution size;
    uint32_t out[10];
    for(unsigned i=0;i<sizeof cases/sizeof *cases;i++){
        assert(soul_resolution_policy(cases[i].aspect,cases[i].scale,cases[i].panel,&size));
        assert(size.width==cases[i].w&&size.height==cases[i].h);
        int classic=cases[i].aspect&&!strcmp(cases[i].aspect,"4:3");
        int w=size.width,h=size.height;
        assert(soul_aspect_stub_size(out,0x100000,0x100100,w,h)==(w*9!=h*16));
        soul_scanout_ratio(&size,&w,&h);
        assert(w==(classic?4:16)&&h==(classic?3:9));
        w=1280;h=720;soul_scanout_ratio(&size,&w,&h);
        assert(w*9==h*16);
    }
    for(int h=1;h<=1080;h++)for(int classic=0;classic<=1;classic++){
        int w=soul_render_width(h,classic);
        assert(w>0&&w<=1920&&!(w&1));
        int delta=w*(classic?3:9)-h*(classic?4:16);
        assert(delta>=-9&&delta<=9);
        assert(soul_extra_aspect(w,h)==(w*9!=h*16));
    }
    assert(!soul_resolution_policy("5:4","1",720,&size));
    assert(!soul_resolution_policy("4:3",".74",720,&size));
    assert(!soul_resolution_policy("4:3","720p",720,&size));
    assert(!soul_resolution_policy(NULL,"1",0,&size));
    assert(!soul_aspect_stub_size(out,0x100000,0x100100,640,481));
    assert(!soul_aspect_stub_size(out,0x100000,0x100100,1922,1081));
    assert(!soul_aspect_stub_size(out,0x100000,0x100100,UINT32_MAX,UINT32_MAX));
    /* The furthest page can be reachable in only one direction. Reject
     * that candidate before writing any code and allow the next one. */
    uintptr_t from=0x10000000,edge=from+(1u<<27)-4;
    uint32_t branch;memset(out,0,sizeof out);
    assert(soul_aspect_branch(from,edge,&branch));
    assert(!soul_aspect_stub(out,edge,from+4));
    for(unsigned i=0;i<10;i++)assert(!out[i]);
    assert(soul_aspect_stub(out,edge-4096,from+4));
    assert(soul_aspect_stub(out,0x100000,0x100100));puts("panel-relative modes, fixed 480p and original predicate passed");return 0;
}
