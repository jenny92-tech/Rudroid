// INPUT: A test compositor with wl_subcompositor and wl_shm
// OUTPUT: Verifies child creation, updates and repeated teardown
// POS: Headless Wayland transport smoke test; no Vulkan device required
#include "../wayland.c"
#include <assert.h>
#include <stdio.h>
int main(void) {
    assert(load_wayland());
    struct wl_display *display = wl_display_connect(NULL);
    assert(display);
    struct overlay host = {0};
    struct wl_registry *registry = wl_display_get_registry(display);
    static const struct wl_registry_listener listener = {global, removed};
    wl_registry_add_listener(registry, &listener, &host);
    assert(wl_display_roundtrip(display) >= 0 && host.compositor);
    struct wl_surface *window = wl_compositor_create_surface(host.compositor);
    setenv("PORTKIT_PERF_OVERLAY","0",1);
#ifdef PORTKIT_KEYBOARD
    struct overlay *pad=portkit_wayland_create(display,window,640,480,"test");
    assert(pad);
    struct keyboard_frame frame={.edges={0,3,6,10,13,16,20},
        .cells="1234567890qwertyuiopasdfghjkl-zxcvbnm_.@"};
    portkit_wayland_present(pad,0);assert(!pad->attached);
    assert(portkit_keyboard_set(&frame));
    portkit_wayland_present(pad,1);
    assert(pad->attached && pad->pixels[0]==236 && pad->pixels[2]==232);
    wl_surface_commit(window);
    assert(wl_display_roundtrip(display)>=0);
    struct wl_buffer *last=pad->attached;
    portkit_wayland_present(pad,2);assert(pad->attached==last);
    frame.focus=1;
    assert(portkit_keyboard_set(&frame));
    portkit_wayland_present(pad,3);assert(pad->attached!=last);
    assert(portkit_keyboard_set(NULL));
    portkit_wayland_present(pad,4);assert(!pad->attached && !pad->pixels);
    wl_surface_commit(window);
    assert(wl_display_roundtrip(display)>=0);
    portkit_wayland_destroy(pad);
    assert(!portkit_keyboard_set(&frame));
    puts("Wayland keyboard, cache, dismiss OK");
#else
    assert(!portkit_wayland_create(display, window, 640, 480, "test"));
#endif
    setenv("PORTKIT_PERF_OVERLAY","1",1);
    for (int i=0; i<2; ++i) {
        struct overlay *o = portkit_wayland_create(display, window, 640, 480, "test");
        assert(o && o->child);
        struct wl_buffer *first = NULL;
        for (int f=0; f<3; f++) {
            if (f==2) sleep(1);
            portkit_wayland_present(o,f);
            assert(o->attached);
            if (f == 0) first = o->attached;
            if (f == 1) assert(first == o->attached);
            if (f == 2) assert(first != o->attached);
            assert(o->pixels[0]==16 && o->pixels[3]==255);
            wl_surface_commit(window);
            assert(wl_display_roundtrip(display)>=0);
        }
        portkit_wayland_destroy(o);
        assert(wl_display_roundtrip(display)>=0);
    }
    wl_surface_destroy(window);
    wl_shm_destroy(host.shm);
    wl_subcompositor_destroy(host.sub);
    wl_compositor_destroy(host.compositor);
    wl_registry_destroy(registry);
    wl_display_disconnect(display);
    puts("Wayland lifecycle OK");
}
