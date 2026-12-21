// INPUT:  SDL video/controller events and Linux-rewritten game modules.
// OUTPUT:  A Linux Vulkan/GLES window, controller snapshots and present counts.
// POS:    Main-thread Linux front end; the original guest runs in a worker.
#include "../host/hle.h"
#include "../host/front.h"
#include "../android/input_backend.h"
extern int dm_linux_menu_scene_context(void);
#include <SDL2/SDL.h>
#include "wait_trace.h"
#include <errno.h>
#include <SDL2/SDL_vulkan.h>
#ifdef DM_LINUX_GLES
#include "window_gles.h"
#define dm_linux_vulkan_private_requested() 0
#define dm_linux_vulkan_bind_window dm_linux_gles_bind_window
#define dm_linux_vulkan_drawable_size dm_linux_gles_drawable_size
#define dm_linux_vulkan_refresh_drawable_size dm_linux_gles_refresh_drawable_size
#define DM_FRONT_BACKEND "gles"
#else
#include "window_vulkan.h"
#define DM_FRONT_BACKEND "vulkan"
#endif
#include "audio_sdl.h"
#include "memory_guard.h"
#include "input_control.h"
#include "keyboard_sdl.h"
#include "exit_menu.h"
#include "display_size.h"
#include "../android/audio_aaudio.h"
#include <stdatomic.h>
#include <time.h>
#include <unistd.h>

static int dm_linux_front_main(int, char **);
#ifdef DM_LINUX_SOULKNIGHT
#include "soulknight_ns/frontend.h"
#elif defined(DM_LINUX_D2R)
#include "d2r/frontend.h"
#else
#error Select a Linux title front end
#endif
static SDL_Window *window;
static _Atomic int input_ready, finished;
static _Atomic uint64_t presented;
static int callback_pacing;
uint64_t dm_front_present_count(void) {return atomic_load(&presented);}
static int guest_result, guest_argc;
static char **guest_argv;
void *dm_android_native_window(void) { return window; }
static int source_ready(void *opaque) { (void)opaque; return atomic_load(&input_ready); }
double front_display_refresh(char *name, size_t capacity) {
    strlcpy(name, "SDL display", capacity);
    SDL_DisplayMode mode;
    return !SDL_GetCurrentDisplayMode(0, &mode) && mode.refresh_rate > 0 ? mode.refresh_rate : 60.0;
}
void dm_android_front_presented(uint64_t frame) {
    uint64_t count=atomic_fetch_add(&presented, 1)+1;
    if(callback_pacing){
        struct timespec now;
        if(!clock_gettime(CLOCK_MONOTONIC,&now))
            fprintf(stderr,"LINUX_FRAME_CALLBACK frame=%llu mono_ns=%llu\n",
                (unsigned long long)count,(unsigned long long)now.tv_sec*1000000000ull+now.tv_nsec);
    }
    if (guest_argv[2] && (frame <= 3 || frame % 60 == 0)) {
        LOG("LINUX_PRESENT frame=%llu", (unsigned long long)frame);
        char temporary[4096];
        if (snprintf(temporary,sizeof temporary,"%s.tmp",guest_argv[2])>=(int)sizeof temporary)
            die("Linux presentation receipt path too long");
        FILE *out=fopen(temporary,"w");
        if (!out) die("Linux presentation receipt open");
        fprintf(out,"{\"original_game_entry_executed\":true,\"" DM_FRONT_BACKEND "_present_callbacks\":%llu,\"render_backend\":\"" DM_FRONT_BACKEND "\","
            "\"main_build_id\":\"%s\",\"visual_correctness_verified\":false,\"gameplay_verified\":false}\n",
            (unsigned long long)count,g_mod[0].build_id);
        if (fclose(out) || rename(temporary,guest_argv[2])) die("Linux presentation receipt commit");
    }
}
void dm_host_shutdown(const char *why) {
    if (!dm_title_exit_requested()) return;
    LOG("LINUX_SHUTDOWN reason=%s presented=%llu", why, (unsigned long long)atomic_load(&presented));
    /* Keep the process-owned SDL window alive through termination. Do not
     * destroy its native handles while a guest render worker can access them. */
    _exit(0);
}
void dm_shot_written(const char *path, int ok) { LOG("LINUX_SCREENSHOT path=%s ok=%d", path, ok); }
int front_text_input(const char *title,const char *sub,const char *guide,
    const char *initial,int maxlen,char *text,int capacity) {
    (void)title;(void)sub;(void)guide;
    extern int g_swkbd_name_panel,g_swkbd_numeric_max;
    return dm_linux_keyboard_request(initial,maxlen,
        dm_title_name_panel(g_swkbd_name_panel),g_swkbd_numeric_max,text,capacity);
}
void dm_ui_text_entered(const char *text) { LOG("LINUX_KEYBOARD returned_text=%d",text&&*text); }
static void *run_guest(void *opaque) {
    (void)opaque;
    int dm_linux_host_main(int, char **);
    guest_result = dm_linux_host_main(guest_argc, guest_argv);
    atomic_store(&finished, 1);
    return NULL;
}
static uint64_t button_bits(SDL_GameController *controller, const Uint8 *keys) {
    static const struct { SDL_GameControllerButton source; SDL_Scancode key; unsigned bit; } map[] = {
        {SDL_CONTROLLER_BUTTON_A,SDL_SCANCODE_RETURN,0}, {SDL_CONTROLLER_BUTTON_B,SDL_SCANCODE_ESCAPE,1},
        {SDL_CONTROLLER_BUTTON_X,SDL_SCANCODE_X,2}, {SDL_CONTROLLER_BUTTON_Y,SDL_SCANCODE_Y,3},
        {SDL_CONTROLLER_BUTTON_LEFTSTICK,SDL_SCANCODE_UNKNOWN,4}, {SDL_CONTROLLER_BUTTON_RIGHTSTICK,SDL_SCANCODE_UNKNOWN,5},
        {SDL_CONTROLLER_BUTTON_LEFTSHOULDER,SDL_SCANCODE_Q,6}, {SDL_CONTROLLER_BUTTON_RIGHTSHOULDER,SDL_SCANCODE_E,7},
        {SDL_CONTROLLER_BUTTON_START,SDL_SCANCODE_TAB,10}, {SDL_CONTROLLER_BUTTON_BACK,SDL_SCANCODE_BACKSPACE,11},
        {SDL_CONTROLLER_BUTTON_DPAD_LEFT,SDL_SCANCODE_LEFT,12}, {SDL_CONTROLLER_BUTTON_DPAD_UP,SDL_SCANCODE_UP,13},
        {SDL_CONTROLLER_BUTTON_DPAD_RIGHT,SDL_SCANCODE_RIGHT,14}, {SDL_CONTROLLER_BUTTON_DPAD_DOWN,SDL_SCANCODE_DOWN,15}
    };
    uint64_t bits = 0;
    for (unsigned i=0; i<sizeof map/sizeof *map; ++i)
        if ((controller && SDL_GameControllerGetButton(controller,map[i].source)) ||
            (map[i].key != SDL_SCANCODE_UNKNOWN && keys[map[i].key])) bits |= 1ull << map[i].bit;
    if (controller && SDL_GameControllerGetAxis(controller,SDL_CONTROLLER_AXIS_TRIGGERLEFT)>8192) bits |= 1ull<<8;
    if (controller && SDL_GameControllerGetAxis(controller,SDL_CONTROLLER_AXIS_TRIGGERRIGHT)>8192) bits |= 1ull<<9;
    return bits;
}
static int dm_linux_front_main(int argc, char **argv) {
    const char *pacing=getenv("DM_LINUX_FRAME_CALLBACK_PACING");
    callback_pacing=pacing&&!strcmp(pacing,"1");
    dm_linux_memory_guard_init();
    if(argc==3&&!strcmp(argv[1],"--audio-probe")) {
        dm_android_audio_metrics stereo,surround;
        int first=dm_android_audio_probe_channels(2,&stereo);
        int second=first?first:dm_android_audio_probe_channels(6,&surround);
        if(first||second){fprintf(stderr,"LINUX_AUDIO_PROBE failed stereo=%d surround=%d\n",first,second);return 1;}
        FILE *out=fopen(argv[2],"w");if(!out)die("Linux audio probe result open");
        fprintf(out,"{\"passed\":true,\"native_audio_driver\":\"%s\",\"stereo_and_six_channel_queues_verified\":true,"
            "\"render_callbacks\":%llu,\"synthetic_probe_pcm_bytes_copied\":%llu,\"test_buffers_released\":%llu,"
            "\"game_entry_executed\":false,"
            "\"hardware_timestamp_verified\":false,\"speaker_audibility_verified\":false,\"original_sdk_events_verified\":false,\"game_frames\":0}\n",
            SDL_GetCurrentAudioDriver(),(unsigned long long)surround.render_callbacks,(unsigned long long)surround.game_bytes_copied,
            (unsigned long long)surround.buffers_released);
        if(fclose(out))die("Linux audio probe result close");return 0;
    }
    int display_probe = argc == 3 && !strcmp(argv[1], "--display-probe");
    int surface_probe = display_probe || (argc == 3 && !strcmp(argv[1], "--surface-probe"));
    if (!surface_probe && (argc != 4 || strcmp(argv[3],"game"))) {
        fprintf(stderr,"usage: d2r-linux PATCH_DIR RESULT_JSON game | --surface-probe RESULT_JSON | --display-probe RESULT_JSON\n"); return 2;
    }
    if (dm_linux_wait_trace_init()) die("Linux wait trace initialization: %s", strerror(errno));
    if (SDL_Init(SDL_INIT_VIDEO|SDL_INIT_GAMECONTROLLER|SDL_INIT_EVENTS)) {
        fprintf(stderr,"LINUX_SDL_INIT_FAILED %s\n",SDL_GetError()); return 1;
    }
    LOG("LINUX_INPUT joysticks=%d first_controller_mapped=%d",SDL_NumJoysticks(),
        SDL_NumJoysticks()>0?SDL_IsGameController(0):0);
#ifdef DM_LINUX_GLES
    if(dm_linux_gles_configure())die("GLES context configuration: %s",SDL_GetError());
#endif
    const char *window_title=dm_title_window_name(surface_probe);
    window = SDL_CreateWindow(window_title,SDL_WINDOWPOS_CENTERED,
        SDL_WINDOWPOS_CENTERED,1280,720,SDL_WINDOW_SHOWN|SDL_WINDOW_FULLSCREEN_DESKTOP|
        (dm_linux_vulkan_private_requested() ? 0 :
#ifdef DM_LINUX_GLES
         SDL_WINDOW_OPENGL));
#else
         SDL_WINDOW_VULKAN));
#endif
    if (!window) { fprintf(stderr,"LINUX_SDL_WINDOW_FAILED %s\n",SDL_GetError()); SDL_Quit(); return 1; }
    /* Use the same Vulkan loader for SDL's surface and the replay backend. */
    if (!dm_linux_vulkan_bind_window(window)) die("Linux Vulkan window binding: %s",SDL_GetError());
    int pixel_width,pixel_height;dm_linux_vulkan_drawable_size(window,&pixel_width,&pixel_height);
    LOG("LINUX_WINDOW driver=%s pixels=%dx%d fullscreen_desktop=true",SDL_GetCurrentVideoDriver(),pixel_width,pixel_height);
    dm_title_drawable(pixel_width,pixel_height);
    const char *shaders=getenv("DM_SHADER_ROOT");
    if (!shaders || !*shaders) die("Set DM_SHADER_ROOT to the shaders translated from this game build");
    void dm_vk_set_shader_root(const char *);
    void dm_vk_set_window(void *);
    dm_vk_set_shader_root(shaders);
    dm_vk_set_window(window);
    if (surface_probe) {
        if (display_probe) { void dm_vk_linux_display_probe(void); dm_vk_linux_display_probe(); }
        FILE *out = fopen(argv[2], "w");
        if (!out) die("Linux surface probe result open");
        fprintf(out, "{\"passed\":true,\"render_backend\":\"" DM_FRONT_BACKEND "\",\"" DM_FRONT_BACKEND "_device_and_surface_created\":true,"
            "\"private_wayland_wsi\":%s,\"test_frames_presented\":%d,\"game_entry_executed\":false,\"game_frames\":0}\n",
            dm_linux_vulkan_private_requested() ? "true" : "false", display_probe ? 1 : 0);
        if (fclose(out)) die("Linux surface probe result close");
        LOG("LINUX_SURFACE_PROBE passed; game_frames=0");
        dm_title_surface_probe(display_probe,pixel_width,pixel_height);
        if (display_probe) {
            Uint32 until=SDL_GetTicks()+3000;
            while ((Sint32)(until-SDL_GetTicks())>0) {
                SDL_Event event; while (SDL_PollEvent(&event)) {}
                SDL_Delay(10);
            }
        }
        /* Retain the SDL window through process termination while the backend
         * owns its native surface; no guest has been started by either probe. */
        return 0;
    }
    atomic_store(&input_ready,1);
    /* Horizon HID uses a fixed logical touch panel; normalized input is
     * independent of the game's render extent and the rotated SDL drawable. */
    dm_android_input_config input={.source="Linux SDL keyboard/gamecontroller",.panel_width=1280,.panel_height=720,
        .source_ready=source_ready,.logical_npad_id=0,.logical_npad_style=1};
    if (dm_android_input_bind(&input)) die("Linux SDL input binding");
    guest_argc=argc; guest_argv=argv;
    pthread_t thread;
    if (pthread_create(&thread,NULL,run_guest,NULL)) die("Linux guest worker");
    SDL_GameController *controller=NULL;
    const char *test_control=getenv("DM_LINUX_INPUT_CONTROL");
    dm_linux_test_input test_input={0};
    dm_title_front_init();
    Uint32 status_next=0,old_window_flags=~0u;
    while (!atomic_load(&finished)) {
        dm_title_poll_exit();
        dm_linux_memory_guard_poll();
        SDL_Event event;
        while (SDL_PollEvent(&event)) {
            dm_linux_audio_event(&event);
            if (event.type==SDL_QUIT) dm_host_shutdown("SDL quit");
            if(dm_linux_keyboard_event(&event))continue;
            if (event.type==SDL_WINDOWEVENT&&event.window.windowID==SDL_GetWindowID(window)) {
                dm_linux_vulkan_refresh_drawable_size(window);
                /* A Wayland surface may receive its first keyboard enter only
                 * after the first attached frame. Do not infer focus loss from
                 * a pre-map flag query and prevent the guest's first frame. */
                if(event.window.event==SDL_WINDOWEVENT_FOCUS_GAINED)dm_focus_set(1);
                else if(event.window.event==SDL_WINDOWEVENT_FOCUS_LOST)dm_focus_set(2);
                else if(event.window.event==SDL_WINDOWEVENT_MINIMIZED||event.window.event==SDL_WINDOWEVENT_HIDDEN)dm_focus_set(3);
            }
            if (event.type==SDL_WINDOWEVENT&&event.window.windowID==SDL_GetWindowID(window)&&
                event.window.event==SDL_WINDOWEVENT_FOCUS_LOST) dm_android_input_cancel();
        }
        if (controller && !SDL_GameControllerGetAttached(controller)) { SDL_GameControllerClose(controller); controller=NULL; }
        if (!controller) for (int i=0;i<SDL_NumJoysticks();++i) if (SDL_IsGameController(i)) {
            controller=SDL_GameControllerOpen(i);
            if(controller){
                char *mapping=SDL_GameControllerMapping(controller);
                LOG("LINUX_CONTROLLER opened name=%s mapping=%s start=plus select=minus",SDL_GameControllerName(controller),mapping?mapping:"unavailable");
                SDL_free(mapping);break;
            }
        }
        const Uint8 *keys=SDL_GetKeyboardState(NULL);
        static const Uint8 no_keys[SDL_NUM_SCANCODES]={0};
        int keyboard_was_active=dm_linux_keyboard_active();
        uint64_t buttons=button_bits(controller,keyboard_was_active?no_keys:keys);
        /* Drain physical keyboard releases as well as controller releases.
         * This bit is modal-only and is never published to the guest. */
        if(keyboard_was_active){for(unsigned i=0;i<SDL_NUM_SCANCODES;i++)if(keys[i]){buttons|=1ull<<63;break;}}
        int32_t lx=controller?SDL_GameControllerGetAxis(controller,SDL_CONTROLLER_AXIS_LEFTX):0;
        int32_t ly=controller?-(int32_t)SDL_GameControllerGetAxis(controller,SDL_CONTROLLER_AXIS_LEFTY):0;
        int32_t rx=controller?SDL_GameControllerGetAxis(controller,SDL_CONTROLLER_AXIS_RIGHTX):0;
        int32_t ry=controller?-(int32_t)SDL_GameControllerGetAxis(controller,SDL_CONTROLLER_AXIS_RIGHTY):0;
        /* SDL has one extra negative step. NX validates symmetric stick limits,
         * including X before publication and Y after axis inversion. */
        if (lx < -32767) lx = -32767;
        if (rx < -32767) rx = -32767;
        if (ly > 32767) ly = 32767;
        if (ry > 32767) ry = 32767;
        Uint32 now=SDL_GetTicks();Uint32 flags=SDL_GetWindowFlags(window);
        if(flags!=old_window_flags || (test_control&&(Sint32)(now-status_next)>=0)) {
            LOG("LINUX_WINDOW_STATE focused=%d visible=%d flags=%#x physical_buttons=%#llx sticks=%d,%d,%d,%d",
                !!(flags&SDL_WINDOW_INPUT_FOCUS),!!(flags&SDL_WINDOW_SHOWN),flags,
                (unsigned long long)buttons,lx,ly,rx,ry);
            old_window_flags=flags;status_next=now+5000;
        }
        if(test_control&&*test_control)dm_linux_test_poll(&test_input,test_control,now,&buttons,&lx,&ly,&rx,&ry);
        int exit_action=dm_title_exit_input(window,buttons,now,flags);
        if(exit_action){buttons=0;lx=ly=rx=ry=0;}
        int keyboard_consumed=dm_linux_keyboard_tick(window,buttons,lx,ly,now)||exit_action;
        if(keyboard_consumed){buttons=0;lx=ly=rx=ry=0;}
        buttons=dm_title_buttons(buttons,lx,ly,rx,ry,now,keyboard_consumed);
        int error=dm_android_input_publish_controller_actions(buttons,lx,ly,rx,ry);
        if (error) die("Linux SDL input publish: %d",error);
        SDL_Delay(5);
    }
    pthread_join(thread,NULL);
    if(controller)SDL_GameControllerClose(controller);
    SDL_DestroyWindow(window); SDL_Quit();
    return guest_result;
}
