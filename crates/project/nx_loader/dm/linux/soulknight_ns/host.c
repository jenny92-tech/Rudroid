// INPUT: Matching Linux-rewritten Soul Knight NS 1.2.0 modules.
// OUTPUT: Original SDK initialization followed by the original Unity nnMain.
// POS: Title bootstrap; shared loading, TLS, services and graphics stay shared.
#include "../../host/dm.h"
#include "runtime_build.h"
#include <sys/mman.h>
#include <unistd.h>

struct dm_flags g_flag;
uint64_t g_t0_ns;
static pthread_t main_thread;
int soul_on_main_thread(void) {return pthread_equal(pthread_self(),main_thread);}
static void *required(const char *name) {
    void *result=guest_sym(name);
    if(!result)die("Soul Knight original SDK symbol missing: %s",name);
    return result;
}

/* Old Unity LZ4 saves SP in guest x18 at entry and uses it for one
 * table load on short matches. Its frame stays at the same SP throughout
 * that loop. Address the same table directly and keep guest x18 intact. */
static void soul_fast_lz4_prepare(module_t *main) {
    const char *value=getenv("DM_SOUL_LZ4_STACK_TABLE");
    if(!value||strcmp(value,"1"))return;
    const size_t at=0x24dc1f4;
    static const uint32_t entry[]={0xd101c3ff,0xa90553f5,0xa9067bf3};
    static const uint32_t local[]={0x39400095,0xd37df0e6,0x14a8a6f8,0x39000295};
    static const uint32_t gate_load[]={0xf9400020,0xf8666807,0xf9000020,0xa94007e0,0x910043ff,0x175758fb};
    if(main->text_end<0x24dc364||main->size<0x4f05e10||
       memcmp(main->base+0x24dbf80,entry,sizeof entry)||
       memcmp(main->base+at-8,local,sizeof local)||
       memcmp(main->base+0x4f05df8,gate_load,sizeof gate_load))
        die("Soul Knight LZ4 stack table source differs");
    long page=sysconf(_SC_PAGESIZE);
    if(page<=0||((unsigned long)page&((unsigned long)page-1)))die("Soul Knight LZ4 page size");
    uint8_t *site=main->base+at;
    void *code=(void *)((uintptr_t)site&~((uintptr_t)page-1));
    const uint32_t load=0xf8666be7; /* ldr x7, [sp, x6] */
    if(mprotect(code,(size_t)page,PROT_READ|PROT_WRITE))die("Soul Knight LZ4 text prepare");
    memcpy(site,&load,sizeof load);
    __builtin___clear_cache((char *)site,(char *)site+sizeof load);
    if(mprotect(code,(size_t)page,PROT_READ|PROT_EXEC))die("Soul Knight LZ4 text seal");
    LOG("SOUL_LZ4_STACK_TABLE site=24dc1f4");
}

int dm_linux_host_main(int argc,char **argv) {
    if(argc!=4||strcmp(argv[3],"game"))return 2;
    main_thread=pthread_self();g_t0_ns=now_ns();
    void crash_thread_init(void);crash_thread_init();
    int diagnostics=getenv("SOULKNIGHT_DIAGNOSTICS")&&!strcmp(getenv("SOULKNIGHT_DIAGNOSTICS"),"1");
    g_flag.imports=diagnostics&&getenv("DM_IMPORTS");
    g_flag.svc=diagnostics&&getenv("DM_SVC");g_flag.dbg=diagnostics;
    void dm_android_svc_set_program_id(uint64_t);
    dm_android_svc_set_program_id(0x0100a0800b83a000ull);
    /* Strong global definitions precede SDK weak allocation operators. The
     * loader binds hidden/protected/local definitions to their own module. */
    const char *names[]={"main","subsdk0","sdk"};
    const char *ids[]={"02242ae4e90dcf439210fe87f692de05","5a7ada8dd7447c10aa244944f64d0aff","ad3fdfbd62a5f4b082d385ffe420d440"};
    void dm_android_loader_probe_allow_unused_force(void);
    dm_android_loader_probe_allow_unused_force();
    load_modules(argv[1],names,3);
    if(g_nmod!=3)die("Soul Knight module count differs");
    for(unsigned i=0;i<3;i++)if(strcmp(g_mod[i].name,names[i])||strcmp(g_mod[i].build_id,ids[i]))
        die("Soul Knight module identity differs: %s",names[i]);
    void soul_aspect_prepare(void);soul_aspect_prepare();
    soul_fast_lz4_prepare(&g_mod[0]);
    void soul_heap_pages_prepare(module_t *sdk);soul_heap_pages_prepare(&g_mod[2]);
    void guest_thread_init(void);guest_thread_init();
    uint32_t svc_thread_main_init(void);uint32_t handle=svc_thread_main_init();
    ((void (*)(void))required("_init_libc0"))();
    ((void (*)(uint64_t,uint64_t))required("nnosInitialize"))(handle,0);
    ((void (*)(void))required("_init_libc1"))();
    ((void (*)(void))required("nninitInitializeSdkModule"))();
    ((void (*)(void))required("nninitStartup"))();
    ((void (*)(void))required("_init_libc2"))();
    run_module_inits();
    char *game_argv[]={"SoulKnightNS",NULL};
    ((void (*)(int))required("_ZN2nn2os11SetHostArgcEi"))(1);
    ((void (*)(char **))required("_ZN2nn2os11SetHostArgvEPPc"))(game_argv);
    ((void (*)(void))required("nnMain"))();
    die("Soul Knight original nnMain unexpectedly returned");
}
