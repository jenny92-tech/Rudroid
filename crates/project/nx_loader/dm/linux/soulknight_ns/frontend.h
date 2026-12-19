// Soul Knight public launch arguments, display probe and graceful exit chord.
int soul_oe_request_exit(void);
int soul_oe_exit_ready(void);
void dm_host_shutdown(const char *);
int main(int argc,char **argv) {
#if defined(DM_SOULKNIGHT_PRODUCTION_BUILD) || defined(DM_SOULKNIGHT_GLES_EXPERIMENT)
#ifdef DM_SOULKNIGHT_PRODUCTION_BUILD
    if(argc!=2){fprintf(stderr,"usage: soulknight-ns NATIVE_DIRECTORY\n");return 2;}
#endif
    char *launch_argv[]={argv[0],argc>1?argv[1]:NULL,NULL,"game",NULL};
    if(argc==2){argv=launch_argv;argc=4;}
#endif
    return dm_linux_front_main(argc,argv);
}
static const char *dm_title_window_name(int probe) { (void)probe;return "元气骑士_ns"; }
#include "resolution_policy.h"
static void dm_title_drawable(int w,int h) {
    if(w<=0||!soul_resolution_policy(getenv("DM_SOUL_ASPECT"),getenv("DM_SOUL_RENDER_SCALE"),h,&soul_render_size))
        die("Invalid Soul Knight drawable, aspect or render scale");
}
static void dm_title_surface_probe(int probe,int w,int h) {
#ifdef DM_LINUX_GLES
    if(probe)printf("SOULKNIGHT_GLES=1\nPORTKIT_DISPLAY_WIDTH=%d\nPORTKIT_DISPLAY_HEIGHT=%d\n",w,h);
#else
    (void)probe;(void)w;(void)h;
#endif
}
static int dm_title_exit_requested(void) { return soul_oe_request_exit(); }
static void dm_title_front_init(void) {}
static void dm_title_poll_exit(void) {
    if(soul_oe_exit_ready())dm_host_shutdown("guest exit handling complete or deadline");
}
static int dm_title_exit_input(SDL_Window *window,uint64_t buttons,Uint32 now,Uint32 flags) {
    (void)window;(void)now;(void)flags;
    if((buttons&((1ull<<10)|(1ull<<11)))==((1ull<<10)|(1ull<<11)))dm_host_shutdown("Select+Start");
    return 0;
}
static uint64_t dm_title_buttons(uint64_t buttons,int lx,int ly,int rx,int ry,Uint32 now,int consumed) {
    (void)lx;(void)ly;(void)rx;(void)ry;(void)now;(void)consumed;return buttons;
}

static int dm_title_name_panel(int requested) { return requested; }
