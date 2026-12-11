// D2R window presentation, menu navigation and optional classic input.
#include "auto_classic_input.h"
extern int dm_linux_classic_target_mode(void);
extern void dm_linux_menu_scene_changed(void);
int main(int argc,char **argv) { return dm_linux_front_main(argc,argv); }
static const char *dm_title_window_name(int probe) {
    return probe?"D2R Vulkan display test (no game)":"Diablo II Resurrected — Linux bring-up";
}
static int dm_title_exit_requested(void) { return 1; }
static void dm_title_poll_exit(void) {}
static void dm_title_surface_probe(int probe,int w,int h) { (void)probe;(void)w;(void)h; }
#ifdef DM_LINUX_GAME_94012
static uint64_t guest_extent;
uint64_t front_game_res(int docked) { (void)docked;return guest_extent; }
#endif
static void dm_title_drawable(int pixel_width,int pixel_height) {
#ifdef DM_LINUX_GAME_94012
    const char *preset=getenv("DM_LINUX_RENDER_PRESET");
    unsigned max_height=1080;
    if(preset) {
        if(!strcmp(preset,"320p"))max_height=320;
        else if(!strcmp(preset,"480p"))max_height=480;
        else if(!strcmp(preset,"720p"))max_height=720;
        else if(strcmp(preset,"native"))die("render preset requires 320p, 480p, 720p or native");
    } else {
        const char *classic=getenv("DM_LINUX_CLASSIC_720P");
        if(classic&&strcmp(classic,"0")&&strcmp(classic,"1"))die("classic 720p requires 0 or 1");
        if(classic&&*classic=='1')max_height=720;
    }
    /* Cap guest render targets before their first allocation. The Linux
     * drawable provides the target extent for upscaling at presentation. */
    guest_extent=dm_linux_display_extent(pixel_width,pixel_height,max_height);
    if(!guest_extent)die("Linux drawable has no usable game extent");
    LOG("LINUX_GAME_EXTENT drawable=%dx%d guest=%ux%u handheld=docked aspect_preserved=1 render_cap=%u",pixel_width,pixel_height,
        (unsigned)guest_extent,(unsigned)(guest_extent>>32),max_height);
#endif
    (void)pixel_width;(void)pixel_height;
}
static DmAutoClassicInput auto_classic;
static int auto_enabled;
static Uint32 auto_rearm_next,scene_input_started,scene_repeat_next;
static uint64_t old_scene_input;
static void dm_title_front_init(void) {
    const char *auto_value=getenv("DM_LINUX_AUTO_CLASSIC");
    if(auto_value&&strcmp(auto_value,"0")&&strcmp(auto_value,"1"))die("auto classic requires 0 or 1");
    auto_enabled=auto_value&&!strcmp(auto_value,"1");
}
static int dm_title_exit_input(SDL_Window *window,uint64_t buttons,Uint32 now,Uint32 flags) {
#ifndef DM_LINUX_GLES
    static Uint32 exit_check_next;
    static int exit_ready;
    static uint64_t exit_previous;
    extern int dm_linux_exit_menu_ready(void),dm_linux_try_menu_exit(void);
    if((Sint32)(now-exit_check_next)>=0||((buttons&~exit_previous)&3)){
        exit_ready=dm_linux_exit_menu_ready();exit_check_next=now+100;
    }
    exit_previous=buttons;
    int keyboard_owner=dm_linux_keyboard_active();
    int exit_action=dm_linux_exit_menu_tick(window,exit_ready&&!keyboard_owner&&!!(flags&SDL_WINDOW_INPUT_FOCUS),buttons,keyboard_owner);
    if(exit_action==2&&dm_linux_exit_menu_ready()){
        if(!dm_linux_try_menu_exit())dm_linux_exit_menu_saving();
    }
    return exit_action;
#else
    (void)window;(void)buttons;(void)now;(void)flags;return 0;
#endif
}
static uint64_t dm_title_buttons(uint64_t buttons,int lx,int ly,int rx,int ry,Uint32 now,int keyboard_consumed) {
    uint64_t scene_input=buttons|(uint64_t)(lx< -8192)<<48|(uint64_t)(lx>8192)<<49|
        (uint64_t)(ly< -8192)<<50|(uint64_t)(ly>8192)<<51;
    if(scene_input&~old_scene_input){int context=dm_linux_menu_scene_context();
        scene_input_started=now;scene_repeat_next=now+300;
        if(context==4||context==5)dm_linux_menu_scene_changed();}
    /* The guest repeats held navigation without another physical edge.
     * Refresh periodically and once after a long hold ends. */
    if(scene_input&&(Sint32)(now-scene_repeat_next)>=0){
        int context=dm_linux_menu_scene_context();scene_repeat_next=now+200;
        if(context==4||context==5)dm_linux_menu_scene_changed();
    }
    if(old_scene_input&&!scene_input&&(Uint32)(now-scene_input_started)>=250){
        int context=dm_linux_menu_scene_context();
        if(context==4||context==5)dm_linux_menu_scene_changed();
    }
    old_scene_input=scene_input;
    if(abs(rx)>8192||abs(ry)>8192)dm_linux_menu_scene_changed();
    if(!keyboard_consumed&&auto_enabled&&(!auto_classic.done||(Sint32)(now-auto_rearm_next)>=0)){int activity=buttons||abs(lx)>8192||abs(ly)>8192||abs(rx)>8192||abs(ry)>8192;unsigned was_done=auto_classic.done;
        /* A completed one-shot only needs a low-rate menu return check.
         * Physical input is published every loop independently. */
        if(was_done)auto_rearm_next=now+250;
        dm_android_input_status sampled;dm_android_input_status_get(&sampled);
        if(dm_auto_classic_input(&auto_classic,dm_linux_classic_target_mode(),now,activity,
            (uint64_t)sampled.returned_state.sampling,sampled.returned_state.buttons,&buttons))
            LOG("LINUX_AUTO_CLASSIC requested original_input=1 process_only=1");
        if(!was_done&&auto_classic.done)LOG("LINUX_AUTO_CLASSIC reached original_target=classic stopped=1");
        if(was_done&&!auto_classic.done)LOG("LINUX_AUTO_CLASSIC rearmed verified_main_menu=1 input_emitted=0");
    }
    return buttons;
}

static int dm_title_name_panel(int requested) { return requested || dm_linux_menu_scene_context()==5; }
