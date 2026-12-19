// INPUT: SDL's live Wayland connection and window, physical device name, presents.
// OUTPUT: Click-through child surface updated only when the bitmap changes.
// POS: Vulkan guests own their swapchains. Never submit or wait on their queues.
#define _GNU_SOURCE
#include "status_hud.h"
#ifdef PORTKIT_KEYBOARD
#include "../soft_keyboard/overlay.h"
#endif
// SDL can run directly on DRM without any Wayland client installed.
// Resolve only after Vulkan has a real Wayland display. The official inline
// protocol wrappers must also use the late-bound entry points and interfaces.
#include <dlfcn.h>
#include <wayland-client-core.h>
static __typeof__(&wl_display_create_queue) hud_wl_display_create_queue;
static __typeof__(&wl_display_roundtrip_queue) hud_wl_display_roundtrip_queue;
static __typeof__(&wl_event_queue_destroy) hud_wl_event_queue_destroy;
static __typeof__(&wl_proxy_add_listener) hud_wl_proxy_add_listener;
static __typeof__(&wl_proxy_create_wrapper) hud_wl_proxy_create_wrapper;
static __typeof__(&wl_proxy_destroy) hud_wl_proxy_destroy;
static __typeof__(&wl_proxy_marshal) hud_wl_proxy_marshal;
static __typeof__(&wl_proxy_marshal_constructor) hud_wl_proxy_marshal_constructor;
static __typeof__(&wl_proxy_marshal_constructor_versioned) hud_wl_proxy_marshal_constructor_versioned;
static __typeof__(&wl_proxy_set_queue) hud_wl_proxy_set_queue;
static __typeof__(&wl_proxy_wrapper_destroy) hud_wl_proxy_wrapper_destroy;
static const struct wl_interface *hud_wl_buffer_interface;
static const struct wl_interface *hud_wl_compositor_interface;
static const struct wl_interface *hud_wl_region_interface;
static const struct wl_interface *hud_wl_registry_interface;
static const struct wl_interface *hud_wl_shm_interface;
static const struct wl_interface *hud_wl_shm_pool_interface;
static const struct wl_interface *hud_wl_subcompositor_interface;
static const struct wl_interface *hud_wl_subsurface_interface;
static const struct wl_interface *hud_wl_surface_interface;

static int load_wayland(void) {
    static void *client;
    if (client) return 1;
    void *lib = dlopen("libwayland-client.so.0", RTLD_NOW | RTLD_LOCAL);
    if (!lib) return 0;
#define LOAD(name) if (!(hud_##name = dlsym(lib, #name))) { dlclose(lib); return 0; }
    LOAD(wl_display_create_queue)
    LOAD(wl_display_roundtrip_queue)
    LOAD(wl_event_queue_destroy)
    LOAD(wl_proxy_add_listener)
    LOAD(wl_proxy_create_wrapper)
    LOAD(wl_proxy_destroy)
    LOAD(wl_proxy_marshal)
    LOAD(wl_proxy_marshal_constructor)
    LOAD(wl_proxy_marshal_constructor_versioned)
    LOAD(wl_proxy_set_queue)
    LOAD(wl_proxy_wrapper_destroy)
    LOAD(wl_buffer_interface)
    LOAD(wl_compositor_interface)
    LOAD(wl_region_interface)
    LOAD(wl_registry_interface)
    LOAD(wl_shm_interface)
    LOAD(wl_shm_pool_interface)
    LOAD(wl_subcompositor_interface)
    LOAD(wl_subsurface_interface)
    LOAD(wl_surface_interface)
#undef LOAD
    client = lib;
    return 1;
}

#define wl_display_create_queue hud_wl_display_create_queue
#define wl_display_roundtrip_queue hud_wl_display_roundtrip_queue
#define wl_event_queue_destroy hud_wl_event_queue_destroy
#define wl_proxy_add_listener hud_wl_proxy_add_listener
#define wl_proxy_create_wrapper hud_wl_proxy_create_wrapper
#define wl_proxy_destroy hud_wl_proxy_destroy
#define wl_proxy_marshal hud_wl_proxy_marshal
#define wl_proxy_marshal_constructor hud_wl_proxy_marshal_constructor
#define wl_proxy_marshal_constructor_versioned hud_wl_proxy_marshal_constructor_versioned
#define wl_proxy_set_queue hud_wl_proxy_set_queue
#define wl_proxy_wrapper_destroy hud_wl_proxy_wrapper_destroy
#define wl_buffer_interface (*hud_wl_buffer_interface)
#define wl_compositor_interface (*hud_wl_compositor_interface)
#define wl_region_interface (*hud_wl_region_interface)
#define wl_registry_interface (*hud_wl_registry_interface)
#define wl_shm_interface (*hud_wl_shm_interface)
#define wl_shm_pool_interface (*hud_wl_shm_pool_interface)
#define wl_subcompositor_interface (*hud_wl_subcompositor_interface)
#define wl_subsurface_interface (*hud_wl_subsurface_interface)
#define wl_surface_interface (*hud_wl_surface_interface)
#include <wayland-client-protocol.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

struct overlay {
    struct wl_compositor *compositor;
    struct wl_subcompositor *sub;
    struct wl_shm *shm;
    struct wl_surface *surface;
    struct wl_buffer *attached;
    struct wl_subsurface *child;
    DmLinuxHudRect rect;
#ifdef PORTKIT_KEYBOARD
    unsigned width,height;
    int keyboard,ready,redraw;
#endif
    uint8_t *pixels;
};

static void global(void *data, struct wl_registry *reg, uint32_t name,
                   const char *iface, uint32_t version) {
    (void)version;
    struct overlay *o = data;
#define BIND(field, type) if (!o->field && !strcmp(iface, type##_interface.name)) \
    o->field = wl_registry_bind(reg, name, &type##_interface, 1)
    BIND(compositor, wl_compositor);
    BIND(sub, wl_subcompositor);
    BIND(shm, wl_shm);
#undef BIND
}

static void removed(void *data, struct wl_registry *reg, uint32_t name) {
    (void)data; (void)reg; (void)name;
}

void portkit_wayland_destroy(struct overlay *o) {
#ifdef PORTKIT_KEYBOARD
    if(o->ready)portkit_keyboard_ready(0);
#endif
    if (o->child) wl_subsurface_destroy(o->child);
    if (o->surface) wl_surface_destroy(o->surface);
    if (o->attached) wl_buffer_destroy(o->attached);
    if (o->shm) wl_shm_destroy(o->shm);
    if (o->sub) wl_subcompositor_destroy(o->sub);
    if (o->compositor) wl_compositor_destroy(o->compositor);
    free(o->pixels);
    free(o);
}

struct overlay *portkit_wayland_create(struct wl_display *display, struct wl_surface *parent,
                                       int width, int height, const char *gpu) {
#ifndef PORTKIT_KEYBOARD
    if (!portkit_hud_requested()) return NULL;
#endif
    if (!display || !parent || width <= 0 || height <= 0 || !load_wayland()) return NULL;
    struct overlay *o = calloc(1, sizeof *o);
    if (!o) return NULL;
    dm_linux_status_hud_init("Vulkan", gpu);
#ifdef PORTKIT_KEYBOARD
    o->width=width;o->height=height;
#else
    if (!dm_linux_status_hud_rect(width, height, &o->rect)) goto fail;
    o->pixels = malloc(o->rect.width * o->rect.height * 4);
    if (!o->pixels) goto fail;
#endif

    // Only at device creation. Never dispatch SDL events on the guest thread.
    struct wl_event_queue *queue = wl_display_create_queue(display);
    if (!queue) goto fail;
    struct wl_display *wrapper = wl_proxy_create_wrapper(display);
    if (!wrapper) { wl_event_queue_destroy(queue); goto fail; }
    wl_proxy_set_queue((struct wl_proxy *)wrapper, queue);
    struct wl_registry *reg = wl_display_get_registry(wrapper);
    wl_proxy_wrapper_destroy(wrapper);
    static const struct wl_registry_listener listener = {global, removed};
    int ok = reg && !wl_registry_add_listener(reg, &listener, o) &&
             wl_display_roundtrip_queue(display, queue) >= 0;
    if (reg) wl_registry_destroy(reg);
    if (o->shm) wl_proxy_set_queue((struct wl_proxy *)o->shm, NULL);
    if (o->sub) wl_proxy_set_queue((struct wl_proxy *)o->sub, NULL);
    if (o->compositor) wl_proxy_set_queue((struct wl_proxy *)o->compositor, NULL);
    wl_event_queue_destroy(queue);
    if (!ok || !o->compositor || !o->sub || !o->shm) goto fail;
    o->surface = wl_compositor_create_surface(o->compositor);
    if (!o->surface) goto fail;
    o->child = wl_subcompositor_get_subsurface(o->sub, o->surface, parent);
    if (!o->child) goto fail;
    wl_subsurface_set_position(o->child, o->rect.x, o->rect.y);
    struct wl_region *empty = wl_compositor_create_region(o->compositor);
    if (!empty) goto fail;
    wl_surface_set_input_region(o->surface, empty);
    wl_region_destroy(empty);
#ifdef PORTKIT_KEYBOARD
    o->ready=1;
    portkit_keyboard_ready(1);
#endif
    return o;
fail:
    portkit_wayland_destroy(o);
    return NULL;
}

void portkit_wayland_present(struct overlay *o, uint64_t frame) {
#ifdef PORTKIT_KEYBOARD
    DmLinuxHudRect r;
    int keyboard=portkit_keyboard_rect(o->width,o->height,&r);
    if(!keyboard&&!dm_linux_status_hud_rect(o->width,o->height,&r)){
        if(o->attached){
            wl_surface_attach(o->surface,NULL,0,0);
            wl_surface_commit(o->surface);
            wl_buffer_destroy(o->attached);o->attached=NULL;
        }
        if(o->pixels){free(o->pixels);o->pixels=NULL;o->rect.width=0;dm_linux_status_hud_invalidate();}
        return;
    }
    if(o->keyboard!=keyboard||o->rect.width!=r.width||o->rect.height!=r.height){
        uint8_t *pixels=malloc((size_t)r.width*r.height*4);
        if(!pixels)return;
        free(o->pixels);o->pixels=pixels;o->rect=r;o->keyboard=keyboard;o->redraw=1;
        dm_linux_status_hud_invalidate();
        wl_subsurface_set_position(o->child,r.x,r.y);
    }
#endif
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts)) return;
    uint64_t ns = (uint64_t)ts.tv_sec * 1000000000 + ts.tv_nsec;
    unsigned w = o->rect.width, h = o->rect.height;
#ifdef PORTKIT_KEYBOARD
    int changed=keyboard?portkit_keyboard_paint(o->pixels,w,h,1,o->redraw):
        dm_linux_status_hud_pixels(o->pixels,w,h,1,ns,frame);
    if(changed<0||(!changed&&!o->redraw))return;
    o->redraw=1;
#else
    if (!dm_linux_status_hud_pixels(o->pixels, w, h, 1, ns, frame)) return;
#endif
    // Immutable backing per changed sample. Never reuse compositor-owned memory
    // or wait for release. A synchronized child latches with the next game frame.
    int bytes = (int)(4 * w * h);
    int fd = memfd_create("portkit-hud", MFD_CLOEXEC);
    if (fd < 0) return;
    struct wl_shm_pool *pool = NULL;
    if (write(fd, o->pixels, bytes) == bytes) pool = wl_shm_create_pool(o->shm, fd, bytes);
    close(fd);
    if (!pool) return;
    struct wl_buffer *buffer = wl_shm_pool_create_buffer(pool, 0, w, h, 4*w, WL_SHM_FORMAT_XRGB8888);
    wl_shm_pool_destroy(pool);
    if (!buffer) return;
    wl_surface_attach(o->surface, buffer, 0, 0);
    wl_surface_damage(o->surface, 0, 0, w, h);
    wl_surface_commit(o->surface);
    // A synchronized subsurface can still have a cached commit until the
    // next parent presentation. Keep the current buffer alive through it.
    // No storage is ever reused and we never wait for a release callback.
    if (o->attached) wl_buffer_destroy(o->attached);
    o->attached = buffer;
#ifdef PORTKIT_KEYBOARD
    o->redraw=0;
#endif
}
