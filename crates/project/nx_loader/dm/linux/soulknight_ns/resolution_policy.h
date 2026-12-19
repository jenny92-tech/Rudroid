/* The launcher scales the drawable's height, with a separate fixed 480p
 * option. Unity 2018.4 in this player accepts at most 1920x1080. */
#pragma once
#include <string.h>

struct soul_resolution {
    int width,height;
    int aspect_w,aspect_h;
};

/* Written once on the SDL owner before starting the guest or the renderer.
 * Window allocation, the aspect predicate and the delayed Unity request must
 * agree even if a compositor subsequently changes the scanout extent. */
extern struct soul_resolution soul_render_size;

static inline unsigned soul_render_width(unsigned height,int classic) {
    /* Round the width to the nearest even pixel, keeping the labelled height. */
    return classic ? 2*((2*height+1)/3) : 2*((8*height+4)/9);
}

static inline int soul_resolution_policy(const char *aspect,const char *scale,int panel_height,
        struct soul_resolution *size) {
    int classic=aspect&&!strcmp(aspect,"4:3");
    if(panel_height<=0||(aspect&&!classic&&strcmp(aspect,"16:9")))return 0;
    int h=panel_height>1080?1080:panel_height;
    if(scale&&strcmp(scale,"1")&&strcmp(scale,"1.0")){
        if(!strcmp(scale,".75")||!strcmp(scale,"0.75"))h=h*3/4;
        else if(!strcmp(scale,".5")||!strcmp(scale,"0.5"))h/=2;
        else if(!strcmp(scale,"480p")){if(h>480)h=480;}
        else return 0;
    }
    if(h<1)h=1;
    *size=(struct soul_resolution){(int)soul_render_width(h,classic),h,classic?4:16,classic?3:9};
    return 1;
}

/* Exact 16:9 already passes the player's check. Only the one selected pair
 * can be emitted into the comparison stub. Both immediates must fit imm12. */
static inline int soul_extra_aspect(unsigned w,unsigned h) {
    return h&&h<=1080&&w<=1920&&w*9!=h*16&&
        (w==soul_render_width(h,0)||w==soul_render_width(h,1));
}

/* A rounded 854x480 source treated as an exact ratio would lose a line at
 * 1080p and trigger a full-frame clear. Fit the intended ratio but sample
 * the entire real crop. Leave unrelated crops (including startup) alone. */
static inline void soul_scanout_ratio(const struct soul_resolution *size,int *w,int *h) {
    if(*w==size->width&&*h==size->height){
        *w=size->aspect_w;
        *h=size->aspect_h;
    }
}
