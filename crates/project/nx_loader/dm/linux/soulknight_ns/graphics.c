// Soul Knight uses ordinary module permissions and the prepared Unity scene.
#include "../../host/hle.h"
#include <unistd.h>
#include <fcntl.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <stdatomic.h>
#include "aspect_policy.h"
#include "resolution_policy.h"
#include "../title_hooks.h"
void dm_title_module_mapped(module_t *m) { (void)m; }
void dm_title_notification_poll(void *address) { (void)address; }
int dm_linux_menu_scene_context(void) { return 0; }
int dm_linux_classic_target_mode(void) { return -1; }
int dm_linux_classic_gameplay_context(void) { return 0; }
void dm_linux_native_hd_admission(int flag) { (void)flag; }
void dm_linux_native_hd_world_frame(int flag,uint64_t frame) { (void)flag; (void)frame; }
void dm_linux_native_hd_profile(uint64_t frame) { (void)frame; }
void dm_linux_native_hd_poll(uint64_t frame) { (void)frame; }

/* Opt-in, source-bound request through this Unity player's own Screen API.
 * Static registration at main2314d34 binds Screen::SetResolution via the
 * RELATIVE slot4b258b0 to2312a30. Its managed caller12091c0 proves four int
 * arguments. No viewport/resource dimensions are patched behind Unity's back.
 * Run on the original nnMain thread, after player initialization; the engine
 * owns resize scheduling, dependent render targets and UI layout. */
struct soul_resolution soul_render_size;
void soul_aspect_prepare(void) {
    int width=soul_render_size.width,height=soul_render_size.height;
    if(!soul_extra_aspect(width,height))return;
    const char *enabled=getenv("DM_SOUL_LOW_RESOLUTION");if(!enabled||strcmp(enabled,"1"))return;
    module_t *m=&g_mod[0];const uint64_t at=0x1f75eb0;
    /* Called immediately after load/identity checks, before module init or SDK
     * threads. Unity's Switch ApplyResolution rejects h/w !=9/16 here. Admit
     * only the selected 4:3 or rounded wide size. Preserve the original resize
     * flags, size limits, render-target rebuild and camera/UI notifications.
     * x9 was the tolerance constant's address and is dead after its ldr. */
    static const uint32_t expected[]={0x2a170108,0x1e204c20,0xbd463521,0x1e212000,
        0x7a409904,0x54000061,0x2a1f03e0,0x14000026};
    if(g_nmod!=3||strcmp(m->name,"main")||strcmp(m->build_id,"02242ae4e90dcf439210fe87f692de05")||
       m->text_end<at+16||memcmp(m->base+at-16,expected,sizeof expected))die("Soul Knight aspect policy source differs");
    long page=sysconf(_SC_PAGESIZE);if(page<=0||((uint64_t)page&((uint64_t)page-1)))die("Soul Knight aspect page size");
    /* Occupied neighbours can send both ordinary hints to the same distant
     * VMA. Look for a free page on either side as in heap_pages.c, without
     * replacing any existing mapping. Both return paths must also fit. */
    uint8_t *stub=MAP_FAILED;uint32_t branch=0;
    uintptr_t base=(uintptr_t)m->base;
    for(size_t gap=0;gap<64u*1024*1024&&stub==MAP_FAILED;gap+=1024*1024){
        uintptr_t hints[]={base+m->size+gap,base-(uintptr_t)page-gap};
        int flags=MAP_PRIVATE|MAP_ANONYMOUS|(gap?MAP_FIXED_NOREPLACE:0);
        for(unsigned i=0;i<2;i++){
            void *mapped=mmap((void *)hints[i],(size_t)page,PROT_READ|PROT_WRITE,flags,-1,0);
            if(mapped==MAP_FAILED)continue;
            if(soul_aspect_branch(base+at,(uintptr_t)mapped,&branch)&&
               soul_aspect_stub_size(mapped,(uintptr_t)mapped,base+at+4,(unsigned)width,(unsigned)height)){
                stub=mapped;break;
            }
            if(munmap(mapped,(size_t)page))die("Soul Knight aspect unused stub unmap");
        }
    }
    if(stub==MAP_FAILED)die("Soul Knight aspect branch reach");
    __builtin___clear_cache((char *)stub,(char *)stub+40);
    if(mprotect(stub,(size_t)page,PROT_READ|PROT_EXEC))die("Soul Knight aspect stub seal");
    void *site=m->base+at;void *site_page=(void *)((uintptr_t)site&~((uintptr_t)page-1));
    if(mprotect(site_page,(size_t)page,PROT_READ|PROT_WRITE))die("Soul Knight aspect startup text prepare");
    memcpy(site,&branch,4);__builtin___clear_cache((char *)site,(char *)site+4);
    if(mprotect(site_page,(size_t)page,PROT_READ|PROT_EXEC))die("Soul Knight aspect startup text seal");
    /* Process-lifetime RX stub; no live-code rewriting or RWX pages. */
    LOG("SOUL_ASPECT_POLICY extra=%dx%d original_modes=preserved hook=1f75eb0 startup_before_guest_init=1",width,height);
}
void dm_title_fullkey_sample(void) {
    uint64_t dm_front_present_count(void);int soul_on_main_thread(void);
    static _Atomic int requested;
    const char *enabled=getenv("DM_SOUL_LOW_RESOLUTION");
    if(atomic_load(&requested) || !enabled || strcmp(enabled,"1") || !soul_on_main_thread() || dm_front_present_count()<360)return;
    int width=soul_render_size.width,height=soul_render_size.height;
    /* Let Unity resize its cameras, targets and UI together. Presentation
     * continues to fit the actual crop; it never stretches a 16:9 image. */
    if(g_nmod!=3 || strcmp(g_mod[0].name,"main") || strcmp(g_mod[0].build_id,"02242ae4e90dcf439210fe87f692de05") || g_mod[0].text_end<=0x2312a40)die("Soul Knight resolution title identity");
    static const uint8_t prologue[16]={0xf6,0x0f,0x1d,0xf8,0xf5,0x53,0x01,0xa9,0xf3,0x7b,0x02,0xa9,0xf3,0x03,0x03,0x2a};
    void *entry=(uint8_t *)g_mod[0].base+0x2312a30;
    void *registered=NULL;
    if(g_mod[0].size<0x4b258b8)die("Soul Knight Screen API slot bounds");
    memcpy(&registered,(uint8_t *)g_mod[0].base+0x4b258b0,sizeof registered);
    if(registered!=entry)die("Soul Knight Screen API registration target differs");
    if(memcmp(entry,prologue,sizeof prologue))die("Soul Knight Screen API prologue differs");
    if(atomic_exchange(&requested,1))return;
    LOG("SOUL_UNITY_RESOLUTION_REQUEST width=%d height=%d fullscreen_mode=1 refresh=0 original_main_thread=1 original_api=2312a30",width,height);
    ((void (*)(int,int,int,int))entry)(width,height,1,0);
    LOG("SOUL_UNITY_RESOLUTION_REQUEST returned; actual presentation extent still requires verification");
}
