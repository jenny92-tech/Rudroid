// D2R allocator measurements and optional reviewed 94012 reclamation policy.
#include "../../host/hle.h"
#include <stdatomic.h>
#include <unistd.h>
#include <sys/mman.h>
#include <errno.h>
#ifndef DM_LINUX_GAME_94012
int dm_title_allocator_stat(module_t *mm,module_t *ms,uint64_t *free_bytes,uint64_t *largest) {
    if (strcmp(mm->build_id,"c5e0c2db39a8d8a3ae2d5dfaaa68e16e") ||
        mm->size<=0x32137a0 || ms->text_end<=0x2f9dbc) return 0;
    uint8_t *allocator=mm->base+0x32137a0;
    if (!allocator[0]) return 0;
    *free_bytes=((uint64_t (*)(void *))(ms->base+0x2f9d78))(allocator);
    *largest=((uint64_t (*)(void *))(ms->base+0x2f9dbc))(allocator);
    return 1;
}
#elif defined(DM_LINUX_GFX)
int dm_linux_guest_heap_contains(uint64_t,uint64_t);
static module_t *d2r_module(const char *name) {
    for (int i=0;i<g_nmod;i++) if (!strcmp(g_mod[i].name,name)) return &g_mod[i];
    return NULL;
}

static struct {
    module_t *main;
    size_t page;
    int diagnostics;
    size_t (*usable_size)(const void *,const void *);
    pthread_once_t sdk_once;
    _Atomic uint64_t discarded_bytes;
    _Atomic unsigned discarded_blocks;
} casc_trim={.sdk_once=PTHREAD_ONCE_INIT};

static void casc_trim_sdk(void) {
    module_t *sdk=d2r_module("sdk");
    if(!sdk||strcmp(sdk->build_id,"2d369d9999e3e10e665106f840ffff9b"))return;
    void *usable=module_sym(sdk,"_ZNK2nn3mem17StandardAllocator9GetSizeOfEPKv");
    if(usable==sdk->base+0x2f9ca8)casc_trim.usable_size=usable;
}

/* The reviewed zero-size branch is an explicit release of an owned CASC
 * buffer. Keep both boundary pages and discard only private payload pages
 * before the original free can publish the address for another worker. */
static void casc_trim_release(void *allocator,void *payload,void (*release)(void *,void *)) {
    const uint8_t *base=casc_trim.main->base;
    uintptr_t address=(uintptr_t)payload,page=casc_trim.page;
    int saved_errno=errno;
    if(allocator==base+0x3211710&&(uintptr_t)release==(uintptr_t)base+0x13f8b8&&
       !(address&(page-1))&&dm_linux_guest_heap_contains(address,1)){
        pthread_once(&casc_trim.sdk_once,casc_trim_sdk);
        size_t bytes=casc_trim.usable_size?casc_trim.usable_size(base+0x32137a0,payload):0;
        if(bytes>=128*1024&&dm_linux_guest_heap_contains(address,bytes)){
            uintptr_t first=address+page,last=(address+bytes-1)&~(page-1);
            int dm_linux_guest_discard_released_pages(uint64_t,uint64_t);
            if(last>first&&dm_linux_guest_discard_released_pages(first,last-first)&&casc_trim.diagnostics){
                uint64_t total=atomic_fetch_add(&casc_trim.discarded_bytes,last-first)+last-first;
                unsigned count=atomic_fetch_add(&casc_trim.discarded_blocks,1)+1;
                if(count==1||(count&63)==0)
                    fprintf(stderr,"LINUX_CASC_TRIM blocks=%u advised_bytes=%llu\n",count,(unsigned long long)total);
            }
        }
    }
    errno=saved_errno;
    release(allocator,payload);
}

void dm_d2r_casc_trim_install(module_t *main) {
    const char *enabled=getenv("DM_LINUX_CASC_TRIM");
    if(!enabled||strcmp(enabled,"1")||strcmp(main->name,"main"))return;
    static const uint32_t release_path[]={0xd000b568,0xf9438908,0xf9401508,0xd63f0100,0xaa1f03e0};
    static const uint8_t empty[24];
    size_t page=(size_t)sysconf(_SC_PAGESIZE);
    if(strcmp(main->build_id,"db0507f36b84200ac05f75d76ed5026f")||main->text_end!=0x1b786a0||
       main->size<=0x32137a0||page<4096||page>65536||(page&(page-1)))
        die("CASC trim requires the reviewed 94012 buffer release path");
    uint8_t *call=main->base+0x1b63310,*stub=main->base+0x1b787a0;
    if(memcmp(call-12,release_path,sizeof release_path)||memcmp(stub,empty,sizeof empty))
        die("CASC trim requires the reviewed 94012 buffer release path");

    const uint32_t instructions[]={0xaa0803e2,0x58000070,0xd61f0200,0xd503201f};
    const uintptr_t target=(uintptr_t)casc_trim_release;
    uint32_t branch=0x94000000u|(uint32_t)((stub-call)/4);
    uint8_t *stub_page=(void *)((uintptr_t)stub&~(page-1)),*call_page=(void *)((uintptr_t)call&~(page-1));
    if(mprotect(stub_page,page,PROT_READ|PROT_WRITE))die("CASC trim stub write protection");
    memcpy(stub,instructions,sizeof instructions);
    memcpy(stub+16,&target,sizeof target);
    if(mprotect(stub_page,page,PROT_READ|PROT_EXEC))die("CASC trim stub execute protection");
    __builtin___clear_cache((char *)stub,(char *)stub+24);
    casc_trim.main=main;
    casc_trim.page=page;
    const char *diagnostics=getenv("D2R_DIAGNOSTICS");
    casc_trim.diagnostics=diagnostics&&!strcmp(diagnostics,"1");
    if(mprotect(call_page,page,PROT_READ|PROT_WRITE))die("CASC trim call write protection");
    memcpy(call,&branch,sizeof branch);
    if(mprotect(call_page,page,PROT_READ|PROT_EXEC))die("CASC trim call execute protection");
    __builtin___clear_cache((char *)call,(char *)call+4);
}
// INPUT: Original SDK allocation return on its own guest thread, exact 94012 CPU pool.
// OUTPUT: Optional reclamation of free interiors under the original SDK mutex.
// POS: Linux 94012 allocator extension; preserves capacity and SDK operations.
#include "cpu_pool_trim.h"
#include "tile_backing.h"
static struct {
    pthread_once_t once;int enabled,active;const char *control;
    _Atomic uint64_t next;atomic_flag busy;
    uint64_t sequence,stable_since,attempts,advised_bytes;int context;
    size_t pool_bytes;
    module_t *main;int (*trylock)(void *);void (*unlock)(void *);int (*owned)(const void *);
    DmCpuTrimRange ranges[8192];unsigned char residency[250*256];
} cpu_trim={.once=PTHREAD_ONCE_INIT,.busy=ATOMIC_FLAG_INIT};
static void cpu_trim_config(void){
    const char *e=getenv("DM_LINUX_CPU_POOL_TRIM");cpu_trim.enabled=e&&!strcmp(e,"1");cpu_trim.active=cpu_trim.enabled;
    cpu_trim.control=getenv("DM_LINUX_CPU_POOL_TRIM_CONTROL");
    if(cpu_trim.control){if(strncmp(cpu_trim.control,"/run/",5))die("CPU pool trim requires private /run control");cpu_trim.active=0;}
}
static int cpu_trim_init(void){
    if(cpu_trim.main)return 1;
    module_t *m=d2r_module("main"),*sdk=d2r_module("sdk");
    static const uint32_t config[]={0x52880008,0x52a1f40a,0x5280c009,0xa9012be8,0x52810008,0xa90223e9};
    const uint32_t allocation[]={0x9100227a,0xaa1a03e0,0x9435cd93,0xf9400260,0x52800201,0xaa1503e2,
        dm_d2r_dt1_pool_call(m,0xe036e4,0x94358087),0xaa0003f9,0xaa1a03e0,0x9435cd94};
    const uint32_t release[]={0xb0011896,0x910be2d6,0x910022d5,0xaa1503e0,0x9435c728,0xf94002c0,0xaa1403e1,
        dm_d2r_dt1_pool_call(m,0xe0508c,0x94357aa5),0xaa1503e0,0x9435c72b};
    static const uint32_t unlock[]={0xb9400808,0x71000508,0xb9000808,0x54000040,0xd65f03c0,0xf900081f,0x91006000,0x1408e685};
    if(!m||!sdk||strcmp(m->build_id,"db0507f36b84200ac05f75d76ed5026f")||strcmp(sdk->build_id,"2d369d9999e3e10e665106f840ffff9b")||
       m->text_end!=0x1b786a0||m->size<0x3116320||sdk->size<0x347fa0||
       memcmp(m->base+0xe036cc,allocation,sizeof allocation)||
       memcmp(m->base+0xe05070,release,sizeof release)||memcmp(sdk->base+0x347f60,unlock,sizeof unlock))die("CPU pool trim requires reviewed original 94012 allocator and SDK");
    /* The preparer can change the MOVZ that passes the capacity to this
     * allocator. Verify its encoding and every surrounding instruction. */
    uint32_t actual[sizeof config/sizeof config[0]];
    memcpy(actual,m->base+0x1348c8,sizeof actual);
    uint32_t capacity_word=actual[1];
    unsigned capacity_mib=(capacity_word>>9)&0xfff;
    actual[1]=config[1];
    if(memcmp(actual,config,sizeof config)||capacity_mib<64||capacity_mib>250||
       capacity_word!=(0x52a0000au|(capacity_mib<<9)))die("CPU pool trim requires reviewed 94012 pool configuration");
    cpu_trim.trylock=(void *)module_sym(sdk,"_ZN2nn2os12TryLockMutexEPNS0_9MutexTypeE");
    cpu_trim.unlock=(void *)module_sym(sdk,"_ZN2nn2os11UnlockMutexEPNS0_9MutexTypeE");
    cpu_trim.owned=(void *)module_sym(sdk,"_ZN2nn2os28IsMutexLockedByCurrentThreadEPKNS0_9MutexTypeE");
    if((void *)cpu_trim.trylock!=sdk->base+0x347ef0||(void *)cpu_trim.unlock!=sdk->base+0x347f60||(void *)cpu_trim.owned!=sdk->base+0x347f80)die("CPU pool trim SDK mutex ABI");
    cpu_trim.pool_bytes=(size_t)capacity_mib*1024*1024;cpu_trim.main=m;return 1;
}
static void cpu_trim_control(void){
    if(!cpu_trim.control)return;
    FILE *f=fopen(cpu_trim.control,"r");if(!f)return;
    char text[96]={0},tail;size_t n=fread(text,1,sizeof text-1,f);int extra=fgetc(f),error=ferror(f);fclose(f);
    unsigned long long pid,sequence;unsigned active;
    if(!n||error||extra!=EOF||memchr(text,0,n)||sscanf(text,"%llu %llu %u %c",&pid,&sequence,&active,&tail)!=3||
       pid!=(unsigned long long)getpid()||!sequence||sequence<=cpu_trim.sequence||active>1)return;
    cpu_trim.sequence=sequence;cpu_trim.active=(int)active;cpu_trim.stable_since=0;
    fprintf(stderr,"LINUX_CPU_POOL_TRIM_CONTROL sequence=%llu active=%u\n",sequence,active);
}
void dm_d2r_cpu_pool_after_allocate(void){
    pthread_once(&cpu_trim.once,cpu_trim_config);if(!cpu_trim.enabled)return;
    uint64_t now=now_ns(),next=atomic_load(&cpu_trim.next);if(now<next)return;
    if(atomic_flag_test_and_set(&cpu_trim.busy))return;
    atomic_store(&cpu_trim.next,now+1000000000);int saved_errno=errno;
    cpu_trim_control();if(!cpu_trim.active||!cpu_trim_init())goto done;
    int dm_linux_menu_scene_context(void),dm_linux_classic_gameplay_context(void);
    int context=dm_linux_classic_gameplay_context()?1:dm_linux_menu_scene_context();
    if(context!=cpu_trim.context){cpu_trim.context=context;cpu_trim.stable_since=now;}
    if(!context||now-cpu_trim.stable_since<5000000000)goto done;
    uintptr_t vars=(uintptr_t)cpu_trim.main->base+0x31162e0,mutex=vars+32;
    if(*(const uint8_t *)mutex!=1||!(cpu_trim.trylock((void *)mutex)&1))goto done;
    // A recursive acquisition indicates that the allocation callback was made
    // inside a pool operation. Release just our level and leave it untouched.
    if(dm_cpu_trim_u32(mutex+8)!=1||!(cpu_trim.owned((void *)mutex)&1))goto unlock;
    uintptr_t base=dm_cpu_trim_u64(vars+8),control=dm_cpu_trim_u64(vars+24);size_t bytes=dm_cpu_trim_u64(vars+16);
    if(base!=control||bytes!=cpu_trim.pool_bytes||!dm_linux_guest_heap_contains(base,bytes))goto unlock;
    DmCpuTrimPlan plan;size_t page=(size_t)sysconf(_SC_PAGESIZE);
    if(!dm_cpu_trim_plan(base,bytes,page,cpu_trim.ranges,8192,&plan)){
        fprintf(stderr,"LINUX_CPU_POOL_TRIM declined=invalid_metadata\n");goto unlock;
    }
    uint64_t advised=0;unsigned calls=0,failed=0;
    for(size_t i=0;i<plan.ranges;i++){
        DmCpuTrimRange r=cpu_trim.ranges[i];if(r.bytes<65536||r.bytes/page>sizeof cpu_trim.residency)continue;
        if(mincore((void *)r.address,r.bytes,cpu_trim.residency))continue;
        size_t resident=0;for(size_t j=0;j<r.bytes/page;j++)resident+=!!(cpu_trim.residency[j]&1);
        if(resident*page<65536)continue;
        if(madvise((void *)r.address,r.bytes,MADV_DONTNEED)){failed++;continue;}
        calls++;advised+=r.bytes;
    }
    cpu_trim.attempts++;cpu_trim.advised_bytes+=advised;
    if(calls||failed||cpu_trim.attempts==1)fprintf(stderr,"LINUX_CPU_POOL_TRIM context=%d original_sdk_lock=1 recursive_depth=1 free_blocks=%zu free_bytes=%zu advised_bytes=%llu calls=%u failed=%u cumulative_advised_bytes=%llu\n",context,plan.blocks,plan.free_bytes,(unsigned long long)advised,calls,failed,(unsigned long long)cpu_trim.advised_bytes);
    atomic_store(&cpu_trim.next,now_ns()+5000000000);
unlock:
    cpu_trim.unlock((void *)mutex);
done:
    errno=saved_errno;atomic_flag_clear(&cpu_trim.busy);
}

#endif
