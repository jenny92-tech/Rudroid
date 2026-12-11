// D2R module validation, graphics settings and live scene queries.
#include "../../host/hle.h"
#include <sys/mman.h>
#include "../title_hooks.h"
#include "../memory_guard.h"
#include "scale3d.h"
#ifndef DM_LINUX_GAME_94012
#include "legacy_graphics.h"
#endif
#include "native_hd.h"
#include "auto_classic_panel.h"
#include "runtime_build.h"
#include "tile_backing.h"
#if defined(DM_LINUX_GFX) && defined(DM_LINUX_GAME_94012)
#include "classic_home_preview.h"
#endif
__attribute__((used)) static const char linux_runtime_game_build[]="D2R-LINUX-GAME-BUILD=" DM_NATIVE_HD_GAME_BUILD;
#ifdef DM_LINUX_GFX
#ifdef DM_LINUX_GAME_94012
/* Called once after the renderer observes a classic world frame. Keep the
 * automatic memory tradeoff specific to the measured board and RAM class. */
int dm_d2r_raw_baselines_allowed(unsigned budget) {
    const char *override=getenv("D2R_CLASSIC_RAW_BASELINES");
    if(override)return !strcmp(override,"1");
    const char *classic=getenv("D2R_CLASSIC30");
    if(!classic||strcmp(classic,"1"))return 0;
    static const char board[]="Rockchip RK3566 RK817 MINILOONG LP4X Board";
    char model[sizeof board+1];
    FILE *file=fopen("/proc/device-tree/model","rb");
    if(!file)return 0;
    size_t length=fread(model,1,sizeof model,file);
    fclose(file);
    if(length!=sizeof board||memcmp(model,board,sizeof board))return 0;
    uint64_t total=nx_meminfo_bytes(1);
    return total>=3584ull*1024*1024&&total<=4096ull*1024*1024&&
        dm_linux_memory_guard_optional(budget);
}
#endif
static int linux_panel_read(void *user,uintptr_t address,void *out,size_t size){
    (void)user;return linux_s3_read(address,out,size);
}
static pthread_mutex_t linux_panel_context_lock=PTHREAD_MUTEX_INITIALIZER;
static int linux_auto_classic_context_locked(const module_t *m,int allow_settings){
    static uintptr_t checked,bad;static int previous[2]={-2,-2};
    uintptr_t base=(uintptr_t)m->base,manager,again;
    if(checked!=base){
        /* Original GetPanel list walks establish pointer/count and name
         * offsets; the original toggle establishes visibility +81. */
        static const uint32_t first[]={0xa9be4ff4,0xa9017bfd,0x910043fd,0xf9404808,
            0xb4000208,0xf9404409,0x8b080d2a,0xf9400128,0xaa0103ec,0xf940050b,
            0x3840156d,0x3840158e,0x3400006d,0x6b0e01bf,0x54ffff80,0x6b0e01bf,
            0x54000740,0x91002129,0xeb0a013f,0x54fffe81};
        static const uint32_t third[]={0xf9403009,0xb4000469,0xf9402c08,0x8b090d09,
            0xf9400113,0xaa0103eb,0xf940066a,0x3840154c,0x3840156d,0x3400006c,
            0x6b0d019f,0x54ffff80,0x6b0d019f,0x540000a0,0x91002108,0xeb09011f,
            0x54fffe81,0x14000013,0xb4000253};
        uint32_t words[sizeof dm_native_hd_toggle/4];
        if(!linux_s3_read(base+DM_NATIVE_HD_PANEL_FIRST,words,sizeof first)||memcmp(words,first,sizeof first)||
           !linux_s3_read(base+DM_NATIVE_HD_PANEL_THIRD,words,sizeof third)||memcmp(words,third,sizeof third)||
           !linux_s3_read(base+DM_NATIVE_HD_TOGGLE,words,sizeof dm_native_hd_toggle)||
           memcmp(words,dm_native_hd_toggle,sizeof dm_native_hd_toggle)){
            if(bad!=base)LOG("LINUX_AUTO_CLASSIC_CONTEXT guards_verified=0 input_suppressed=1");
            bad=base;return -1;
        }
        checked=base;
        LOG("LINUX_AUTO_CLASSIC_CONTEXT guards_verified=1 build=%s read_only=1",DM_NATIVE_HD_GAME_BUILD);
    }
    if(!linux_s3_read(base+DM_NATIVE_HD_PANEL_MANAGER,&manager,sizeof manager))return -1;
    int ready=dm_auto_classic_panel_context(linux_panel_read,NULL,manager,base+DM_NATIVE_HD_HUD_VTABLE,allow_settings);
    if(!linux_s3_read(base+DM_NATIVE_HD_PANEL_MANAGER,&again,sizeof again)||manager!=again)return -1;
    if(ready!=previous[allow_settings]){LOG("LINUX_AUTO_CLASSIC_CONTEXT hud_ready=%d main_menu_ready=%d menu_input_suppressed=%d scene_policy=%d context=%d",ready==1,ready==2,ready!=1,allow_settings,ready);previous[allow_settings]=ready;}
    return ready;
}
static int linux_auto_classic_context(const module_t *m){
    pthread_mutex_lock(&linux_panel_context_lock);int result=linux_auto_classic_context_locked(m,0);pthread_mutex_unlock(&linux_panel_context_lock);
    return result;
}
/* Read only the reviewed title's original target-mode word. Menus/loading
 * retain their original input routing; no guest toggle function is called. */
int dm_linux_classic_target_mode(void){
    if(dm_nvn_frame_count()<30)return -1;
    for(int i=0;i<g_nmod;i++)if(!strcmp(g_mod[i].name,"main")){
        const module_t *m=&g_mod[i];uint32_t target;
        if(strcmp(m->build_id,DM_NATIVE_HD_BUILD)||m->text_end!=DM_NATIVE_HD_TEXT_END||
           m->data_off!=DM_NATIVE_HD_DATA||m->size<DM_NATIVE_HD_BLEND+12||
           !linux_s3_read((uintptr_t)m->base+DM_NATIVE_HD_BLEND+8,&target,4))return -1;
        if(target!=0&&target!=0x3f800000)return -1;
        int context=linux_auto_classic_context(m);
        if(context==2)return 2;
        if(target==0)return 0;
        return context==1?1:-1;
    }
    return -1;
}
/* Residency changes need both the classic target and a verified live HUD.
 * target mode zero alone also occurs while loading or behind modal menus. */
static int linux_classic_gameplay(int settled){
    if(dm_nvn_frame_count()<30)return 0;
    for(int i=0;i<g_nmod;i++)if(!strcmp(g_mod[i].name,"main")){
        const module_t *m=&g_mod[i];uint32_t blend[3];
        if(strcmp(m->build_id,DM_NATIVE_HD_BUILD)||m->text_end!=DM_NATIVE_HD_TEXT_END||
           m->data_off!=DM_NATIVE_HD_DATA||m->size<DM_NATIVE_HD_BLEND+12||
           !linux_s3_read((uintptr_t)m->base+DM_NATIVE_HD_BLEND,blend,sizeof blend)||blend[2]!=0||(settled&&blend[0]!=0))return 0;
        return linux_auto_classic_context(m)==1;
    }
    return 0;
}
int dm_linux_classic_gameplay_context(void){ return linux_classic_gameplay(0); }
#ifdef DM_LINUX_GAME_94012
int dm_linux_settled_classic_gameplay(void){ return linux_classic_gameplay(1); }
#endif
int dm_linux_menu_scene_context(void){
    if(dm_nvn_frame_count()<30)return 0;
    for(int i=0;i<g_nmod;i++)if(!strcmp(g_mod[i].name,"main")){
        const module_t *m=&g_mod[i];
        if(strcmp(m->build_id,DM_NATIVE_HD_BUILD)||m->text_end!=DM_NATIVE_HD_TEXT_END||
           m->data_off!=DM_NATIVE_HD_DATA||m->size<DM_NATIVE_HD_BLEND+12)return 0;
        pthread_mutex_lock(&linux_panel_context_lock);int result=linux_auto_classic_context_locked(m,1);pthread_mutex_unlock(&linux_panel_context_lock);
        return result>=2&&result<=5?result:0;
    }
    return 0;
}
int dm_linux_exit_menu_ready(void){
    if(dm_nvn_frame_count()<30)return 0;
    for(int i=0;i<g_nmod;i++)if(!strcmp(g_mod[i].name,"main")){
        const module_t *m=&g_mod[i];uintptr_t manager,again;int ready=0;
        if(strcmp(m->build_id,DM_NATIVE_HD_BUILD)||m->text_end!=DM_NATIVE_HD_TEXT_END||m->data_off!=DM_NATIVE_HD_DATA)return 0;
        pthread_mutex_lock(&linux_panel_context_lock);
        if(linux_auto_classic_context_locked(m,0)==2&&
           linux_s3_read((uintptr_t)m->base+DM_NATIVE_HD_PANEL_MANAGER,&manager,sizeof manager)){
            ready=dm_auto_classic_exit_main(linux_panel_read,NULL,manager);
            if(!linux_s3_read((uintptr_t)m->base+DM_NATIVE_HD_PANEL_MANAGER,&again,sizeof again)||manager!=again)ready=0;
        }
        pthread_mutex_unlock(&linux_panel_context_lock);return ready;
    }
    return 0;
}
#ifndef DM_LINUX_GAME_94012
/* Reproduce the original 90447 value-read callbacks, rather than mistaking
 * a Cvar's registration default/range fields for its current graphics value. */
static int linux_settings_value_callback(const module_t *m,uintptr_t storage,uint32_t *value) {
    uintptr_t tagged,table,function;
    if(!linux_s3_read(storage,&tagged,sizeof tagged))return 0;
    uintptr_t object=(tagged&1)?tagged&~(uintptr_t)1:storage;
    if(!linux_s3_read(object,&table,sizeof table)||
       !linux_s3_read(table+0x10,&function,sizeof function))return 0;
    /* Only emulate reviewed, read-only 90447 callbacks. Do not call
     * an arbitrary function merely because its pointer is in executable text. */
    static const uint32_t clamp[]={0xaa0003e8,0xb9400029,0xb9400800,0x6b09001f,
        0x5400008c,0xb9400d08,0x6b09011f,0x1a89b100,0xd65f03c0};
    static const uint32_t identity[]={0xb9400020,0xd65f03c0};
    uint32_t actual[9];uintptr_t base=(uintptr_t)m->base;
    if(function==base+0x2eda10&&linux_s3_read(function,actual,sizeof identity)&&!memcmp(actual,identity,sizeof identity))return 1;
    if(function==base+0x102d788&&linux_s3_read(function,actual,sizeof clamp)&&!memcmp(actual,clamp,sizeof clamp)){
        int32_t bounds[2],current;memcpy(&current,value,4);
        if(!linux_s3_read(object+8,bounds,sizeof bounds))return 0;
        if(current<bounds[0])*value=(uint32_t)bounds[0];
        else if(current>bounds[1])*value=(uint32_t)bounds[1];
        return 1;
    }
    /* These getters convert the internal range to the settings-file enum.
     * Texture/atmosphere/detail zero are stored as 2, shadow as 1,
     * transparency as 3.
     * Raw Cvar values must not be reported as effective quality levels. */
    static const struct { uintptr_t offset;uint32_t subtract,instruction; } enums[]={
        {0x2fde70,2,0x51000900},{0x2fe80c,1,0x51000500},
        {0x2fe4a4,2,0x51000900},{0x2fe658,3,0x51000d00},
        {0x2fe13c,2,0x51000900},{0x2fe2f0,2,0x51000900}
    };
    for(unsigned i=0;i<sizeof enums/sizeof *enums;i++) {
        uint32_t expected[]={0xb9400028,enums[i].instruction,0xd65f03c0};
        if(function==base+enums[i].offset&&linux_s3_read(function,actual,sizeof expected)&&
           !memcmp(actual,expected,sizeof expected)){
            *value-=enums[i].subtract;return 1;
        }
    }
    return 0;
}
static void linux_settings_audit(void) {
    static int configured,enabled;static uint64_t next;
    if(!configured){enabled=getenv("DM_LINUX_SETTINGS_AUDIT")!=NULL;configured=1;}
    if(!enabled || dm_nvn_frame_count()<30 || now_ns()<next)return;
    next=now_ns()+5000000000;
    module_t *m=NULL;for(int i=0;i<g_nmod;i++)if(!strcmp(g_mod[i].name,"main")){m=&g_mod[i];break;}
    if(!m || strcmp(m->build_id,"c5e0c2db39a8d8a3ae2d5dfaaa68e16e")||m->text_end!=0x19e4b20)return;
    static const struct { const char *name;uintptr_t offset; } settings[]={
        {"Texture Quality",0x2b9aa48},{"Shadow Quality",0x2b9b490},
        {"Light Quality",0x2b99cf8},{"Atmospherics Quality",0x2b9b1a0},
        {"Transparency Quality",0x2b9b318},{"Vfx Quality",0x2b9b8f8},
        {"Ambient Occlusion Quality",0x2b9ad38},{"Anti Aliasing",0x2b9b608},{"Vfx Lighting Quality",0x2b9ba70},
        {"Character Detail",0x2b9aeb0},{"Environment Detail",0x2b9b028},{"Texture Anisotropy",0x2b9abc0}
    };
    for(unsigned i=0;i<sizeof settings/sizeof *settings;i++) {
        uint32_t words[9];
        if(linux_s3_read((uintptr_t)m->base+settings[i].offset+0x20,words,sizeof words))
            LOG("LINUX_SETTINGS_AUDIT name=%s fields20_40=%#x,%#x,%#x,%#x,%#x,%#x,%#x,%#x,%#x frame=%llu",
                settings[i].name,words[0],words[1],words[2],words[3],words[4],words[5],words[6],words[7],words[8],
                (unsigned long long)dm_nvn_frame_count());
        if(getenv("DM_LINUX_SETTINGS_VALUES")) {
            uintptr_t object=(uintptr_t)m->base+settings[i].offset;
            uint32_t value;
            if(linux_s3_read(object+0xc,&value,sizeof value)&&
               linux_settings_value_callback(m,object+0xc8,&value)&&
               linux_settings_value_callback(m,object+0x118,&value))
                LOG("LINUX_SETTINGS_VALUE name=%s value=%u frame=%llu",settings[i].name,value,
                    (unsigned long long)dm_nvn_frame_count());
            else LOG("LINUX_SETTINGS_VALUE_UNVERIFIED name=%s frame=%llu",settings[i].name,
                (unsigned long long)dm_nvn_frame_count());
        }
    }
}
#endif
#else
static void linux_settings_audit(void) {}
#endif


void dm_title_notification_poll(void *address) {
    linux_scale3d_tick(address);
#ifndef DM_LINUX_GAME_94012
    linux_legacy_graphics_tick(address);
    linux_settings_audit();
#endif
}

void dm_title_module_mapped(module_t *m) {
    if (!strcmp(m->name,"main") && strcmp(m->build_id,DM_NATIVE_HD_BUILD) &&
        (!strcmp(m->build_id,"db0507f36b84200ac05f75d76ed5026f") ||
         !strcmp(m->build_id,"c5e0c2db39a8d8a3ae2d5dfaaa68e16e")))
        die("D2R main module differs from runtime build %s",DM_NATIVE_HD_GAME_BUILD);
    if(!strcmp(m->name,"main")&&!strcmp(m->build_id,DM_NATIVE_HD_BUILD)&&dm_native_hd_control(m->base,m->size)){
        if(!dm_native_hd_validate(m->base,m->size))die("native HD trailer validation failed");
        uint32_t control=dm_native_hd_control(m->base,m->size);
        if(mprotect(m->base+control,DM_NATIVE_HD_PAGE,PROT_READ|PROT_WRITE))die("native HD data page mprotect");
        LOG("LINUX_NATIVE_HD_DATA offset=%#x bytes=%u executable=0 key_page_writable=0",control,DM_NATIVE_HD_PAGE);
    }
#if defined(DM_LINUX_GFX) && defined(DM_LINUX_GAME_94012)
    dm_d2r_dt1_backing_install(m);
    void dm_d2r_casc_trim_install(module_t *);
    dm_d2r_casc_trim_install(m);
    dm_d2r_classic_home_install(m);
#endif
}

void dm_title_fullkey_sample(void) {}
