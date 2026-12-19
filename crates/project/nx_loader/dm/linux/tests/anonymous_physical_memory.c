// INPUT: Production SVCs on synthetic anonymous alias/stack/heap address regions.
// OUTPUT: QueryMemory boundaries, partial split/merge, lock exclusion and clean failures.
// POS: Linux CPU fixture; no guest modules, GPU, device or player data.
#include "../../host/hle.h"
#include <errno.h>
#include <sched.h>
#include <signal.h>
#include <stdatomic.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

struct dm_flags g_flag;
uint64_t g_t0_ns;
module_t g_mod[MAX_MOD];int g_nmod;
static _Atomic unsigned checks;
static int fail_madvise_once;
static uintptr_t fail_mprotect_address;
static size_t fail_mprotect_length;
static int fail_mprotect_protection;
#define CHECK(x) do { checks++;if(!(x)){fprintf(stderr,"anonymous physical memory failed line %d: %s\n",__LINE__,#x);exit(1);} } while(0)
uint64_t now_ns(void) { struct timespec t;clock_gettime(CLOCK_MONOTONIC,&t);return (uint64_t)t.tv_sec*1000000000+t.tv_nsec; }
uint64_t guest_ns(void) { return now_ns(); }
void hlecount_svc(int number) { (void)number; }
int svc_thread(int number,uint64_t *regs) { (void)number;(void)regs;return 0; }
uint64_t svc_host_call(int number,uint64_t *regs) { (void)number;(void)regs;return 0; }
uint64_t dm_entropy64(void) { return 0; }
module_t *module_of(const void *p) { (void)p;return NULL; }
void *module_sym(module_t *m,const char *name) { (void)m;(void)name;return NULL; }
void dm_backtrace(uint64_t fp) { (void)fp; }
void soul_svc_enter(uint64_t *regs,uint64_t pc) { (void)regs;(void)pc; }
void soul_svc_leave(void) {}
int __real_madvise(void *,size_t,int);
int __wrap_madvise(void *p,size_t n,int advice) {
    if(fail_madvise_once&&advice==MADV_DONTNEED){fail_madvise_once=0;errno=EIO;return -1;}
    return __real_madvise(p,n,advice);
}
int __real_mprotect(void *,size_t,int);
int __wrap_mprotect(void *p,size_t n,int protection) {
    if(fail_mprotect_length&&(uintptr_t)p==fail_mprotect_address&&n==fail_mprotect_length&&
       protection==fail_mprotect_protection){errno=ENOMEM;return -1;}
    return __real_mprotect(p,n,protection);
}

#ifndef DM_TEST_HLE_SVC_SOURCE
#define DM_TEST_HLE_SVC_SOURCE "../../host/hle_svc.c"
#endif
#include DM_TEST_HLE_SVC_SOURCE

typedef struct {uint64_t base,size;uint32_t state,attribute,permission;} span;

static uint64_t physical(int number,void *address,size_t size) {
    uint64_t regs[31]={(uintptr_t)address,size};svc_dispatch(number,regs,0);return regs[0];
}
static uint64_t memory_svc(int number,uint64_t first,uint64_t second,uint64_t third) {
    uint64_t regs[31]={first,second,third};svc_dispatch(number,regs,0);return regs[0];
}
static span query(uint64_t address) {
    uint64_t info[9]={0};uint64_t regs[31]={(uintptr_t)info,0,address};
    CHECK(!svc_dispatch(0x06,regs,0)&&!regs[0]);
    return (span){info[0],info[1],((uint32_t *)info)[4],((uint32_t *)info)[5],((uint32_t *)info)[6]};
}
static void check_span(uint64_t address,uint64_t base,uint64_t size,uint32_t state,uint32_t permission) {
    span s=query(address);CHECK(s.base==base&&s.size==size&&s.state==state&&s.permission==permission);
}
static void filled(const uint8_t *p,size_t n,uint8_t value) {
    for(size_t i=0;i<n;i++)CHECK(p[i]==value);
}
static void no_access(uint8_t *address) {
    pid_t child=fork();CHECK(child>=0);
    if(!child){struct rlimit no_core={0,0};setrlimit(RLIMIT_CORE,&no_core);volatile uint8_t value=*address;(void)value;_exit(0);}
    int status;CHECK(waitpid(child,&status,0)==child);CHECK(WIFSIGNALED(status)&&WTERMSIG(status)==SIGSEGV);
}
static void arm_mprotect_failure(void *address,size_t size,int protection) {
    fail_mprotect_address=(uintptr_t)address;fail_mprotect_length=size;fail_mprotect_protection=protection;
}
static void disarm_mprotect_failure(void) {fail_mprotect_address=0;fail_mprotect_length=0;fail_mprotect_protection=0;}

typedef struct {uint64_t address,size,result;_Atomic int ready,done;} blocked_call;
static void *query_call(void *opaque) {
    blocked_call *call=opaque;atomic_store(&call->ready,1);span s=query(call->address);(void)s;
    atomic_store(&call->done,1);return NULL;
}
static void *physical_call(void *opaque) {
    blocked_call *call=opaque;atomic_store(&call->ready,1);
    call->result=physical(0x2c,(void *)(uintptr_t)call->address,call->size);
    atomic_store(&call->done,1);return NULL;
}
static void expect_map_lock_blocks(blocked_call *call,void *(*entry)(void *)) {
    pthread_t thread;struct timespec delay={0,50000000};
    pthread_mutex_lock(&g_map_lock);CHECK(!pthread_create(&thread,NULL,entry,call));
    while(!atomic_load(&call->ready))sched_yield();
    nanosleep(&delay,NULL);CHECK(!atomic_load(&call->done));
    pthread_mutex_unlock(&g_map_lock);CHECK(!pthread_join(thread,NULL));CHECK(atomic_load(&call->done));
}

static void no_write(uint8_t *address) {
    pid_t child=fork();CHECK(child>=0);
    if(!child){struct rlimit no_core={0,0};setrlimit(RLIMIT_CORE,&no_core);*address=0xEF;_exit(0);}
    int status;CHECK(waitpid(child,&status,0)==child);CHECK(WIFSIGNALED(status)&&WTERMSIG(status)==SIGSEGV);
}
#ifdef DM_TEST_FILE_BACKING
static off_t fail_fallocate_offset=-1;
static int simulate_reserve_edge;
static uint64_t simulated_free;
int __real_fstatvfs(int,struct statvfs *);
int __wrap_fstatvfs(int fd,struct statvfs *value) {
    int rc=__real_fstatvfs(fd,value);
    if(!rc && simulate_reserve_edge)value->f_bavail=simulated_free/(value->f_frsize?value->f_frsize:value->f_bsize);
    return rc;
}
int __real_fallocate(int,int,off_t,off_t);
int __wrap_fallocate(int fd,int mode,off_t offset,off_t size) {
    if(mode==FALLOC_FL_KEEP_SIZE && offset==fail_fallocate_offset){fail_fallocate_offset=-1;errno=ENOSPC;return -1;}
    int rc=__real_fallocate(fd,mode,offset,size);
    if(!rc && simulate_reserve_edge && mode==FALLOC_FL_KEEP_SIZE)simulated_free-=(uint64_t)size;
    return rc;
}
#endif
#ifdef DM_TEST_FILE_BACKING
int dm_linux_memory_guard_optional(uint64_t bytes) {(void)bytes;return 1;}
static void *promote_call(void *opaque) {
    blocked_call *call=opaque;atomic_store(&call->ready,1);
    dm_linux_alias_ram_pool((void *)(uintptr_t)call->address,call->size,0);
    atomic_store(&call->done,1);return NULL;
}
static void test_sdk_discard(size_t page) {
    uint8_t *middle=g_alias+page;
    CHECK(!physical(0x2c,g_alias,3*page));
    memset(g_alias,0x51,3*page);
    CHECK(!dm_linux_guest_discard_alias_pages((uintptr_t)middle+1,page));
    CHECK(!dm_linux_guest_discard_alias_pages((uintptr_t)middle,3*page));
    CHECK(!memory_svc(0x02,(uintptr_t)middle,page,1));
    CHECK(!dm_linux_guest_discard_alias_pages((uintptr_t)middle,page));
    CHECK(!memory_svc(0x02,(uintptr_t)middle,page,3));
    fail_madvise_once=1;
    CHECK(!dm_linux_guest_discard_alias_pages((uintptr_t)middle,page));
    filled(middle,page,0x51);
    CHECK(dm_linux_guest_discard_alias_pages((uintptr_t)middle,page));
    unsigned char resident=1;
    CHECK(!mincore(middle,page,&resident)&&!(resident&1));
    check_span((uintptr_t)middle,(uintptr_t)g_alias,3*page,5,3);
    filled(g_alias,page,0x51);filled(middle,page,0);filled(middle+page,page,0x51);
    memset(middle,0x62,page);
    CHECK(!physical(0x2c,middle,page));filled(middle,page,0x62);
    CHECK(!physical(0x2d,g_alias,3*page));
}
#endif
int main(int argc,char **argv) {
    long native_page=sysconf(_SC_PAGESIZE);CHECK(native_page>0);size_t page=(size_t)native_page;
    uint8_t *address_space=mmap(NULL,32*page,PROT_NONE,MAP_PRIVATE|MAP_ANONYMOUS|MAP_NORESERVE,-1,0);CHECK(address_space!=MAP_FAILED);
    g_as=address_space;g_reserve=32*page;
    g_alias=address_space+8*page;g_alias_cap=8*page;
    g_stack=address_space+16*page;g_stack_cap=8*page;
    g_heap=address_space+24*page;g_heap_cap=8*page;g_heap_cur=0;g_nmap=0;
    CHECK(!memory_svc(0x01,0,8*page,0));uint8_t *source=g_heap;
    memset(source,0x61,8*page);
#ifdef DM_TEST_FILE_BACKING
    test_sdk_discard(page);
    const char *root=getenv("DM_TEST_BACKING_ROOT");if(!root)root="/tmp";
    char directory[1400];CHECK(snprintf(directory,sizeof directory,"%s/svc-memory-XXXXXX",root)>0);
    CHECK(mkdtemp(directory));CHECK(!dm_linux_alias_backing_init(&g_alias_backing,directory,g_alias,g_alias_cap));
    int pools=0,reserve_edge=0;
    for(int i=1;i<argc;i++) {
        if(!strcmp(argv[i],"--defer"))CHECK(!dm_linux_alias_backing_configure_defer(&g_alias_backing,2*page));
        else if(!strcmp(argv[i],"--pools")){CHECK(!dm_linux_alias_pools_init(&g_alias_pools,2*page,NULL));pools=1;}
        else if(!strcmp(argv[i],"--reserve-edge"))reserve_edge=1;
        else CHECK(0);
    }
#else
    (void)argc;(void)argv;
#endif
    /* Normal physical pages, free holes and both neighbouring live byte sets. */
    check_span((uintptr_t)g_alias,(uintptr_t)g_as,24*page,0,0);
    CHECK(!physical(0x2c,g_alias+page,4*page));
    check_span((uintptr_t)(g_alias+page),(uintptr_t)(g_alias+page),4*page,5,3);
#ifdef DM_TEST_FILE_BACKING
    if(pools){blocked_call promotion={0};promotion.address=(uintptr_t)(g_alias+page);promotion.size=page;
        expect_map_lock_blocks(&promotion,promote_call);CHECK(g_alias_pools.bytes==page);}
    if(reserve_edge) {
        CHECK(pools);simulate_reserve_edge=1;simulated_free=128ull*1024*1024+page;
        CHECK(!physical(0x2c,g_alias+6*page,page));CHECK(simulated_free==128ull*1024*1024);
        simulate_reserve_edge=0;filled(g_alias+6*page,page,0);CHECK(!physical(0x2d,g_alias+6*page,page));
    }
#endif
    for(size_t i=1;i<5;i++)memset(g_alias+i*page,(int)(0x20+i),page);
#ifdef DM_TEST_FILE_BACKING
    CHECK(!dm_linux_guest_discard_alias_pages((uintptr_t)(g_alias+2*page),page));
    filled(g_alias+2*page,page,0x22);
#endif
    CHECK(!physical(0x2d,g_alias+2*page,page));
    check_span((uintptr_t)(g_alias+page),(uintptr_t)(g_alias+page),page,5,3);
    check_span((uintptr_t)(g_alias+3*page),(uintptr_t)(g_alias+3*page),2*page,5,3);
    check_span((uintptr_t)(g_alias+2*page),(uintptr_t)(g_alias+2*page),page,0,0);no_access(g_alias+2*page);
    filled(g_alias+page,page,0x21);filled(g_alias+3*page,page,0x23);filled(g_alias+4*page,page,0x24);
    /* A partial overlap fills only free gaps, including a new suffix. A repeat
     * succeeds without resetting live bytes or replacing a private COW pool. */
    CHECK(!physical(0x2c,g_alias+page,5*page));
    check_span((uintptr_t)(g_alias+page),(uintptr_t)(g_alias+page),5*page,5,3);
    filled(g_alias+page,page,0x21);filled(g_alias+2*page,page,0);filled(g_alias+3*page,page,0x23);
    filled(g_alias+4*page,page,0x24);filled(g_alias+5*page,page,0);
    CHECK(!physical(0x2c,g_alias+page,page));filled(g_alias+page,page,0x21);
    CHECK(!physical(0x2d,g_alias,8*page));CHECK(!physical(0x2d,g_alias,8*page));
    check_span((uintptr_t)g_alias,(uintptr_t)g_as,24*page,0,0);no_access(g_alias+page);

    /* Failure at a later free gap rolls back earlier new gaps, retaining the
     * original disjoint mappings and not exposing any initially free page. */
    CHECK(!physical(0x2c,g_alias,page));CHECK(!physical(0x2c,g_alias+2*page,page));
    CHECK(!physical(0x2c,g_alias+4*page,2*page));
    memset(g_alias,0x40,page);memset(g_alias+2*page,0x42,page);memset(g_alias+4*page,0x44,2*page);
#ifdef DM_TEST_FILE_BACKING
    fail_fallocate_offset=(off_t)(3*page);
#else
    arm_mprotect_failure(g_alias+3*page,page,PROT_READ|PROT_WRITE);
#endif
    CHECK(physical(0x2c,g_alias,8*page));disarm_mprotect_failure();
    check_span((uintptr_t)g_alias,(uintptr_t)g_alias,page,5,3);
    check_span((uintptr_t)(g_alias+2*page),(uintptr_t)(g_alias+2*page),page,5,3);
    no_access(g_alias+page);no_access(g_alias+3*page);
    filled(g_alias,page,0x40);filled(g_alias+2*page,page,0x42);filled(g_alias+4*page,2*page,0x44);

    /* Permission overlays follow the same lifetime. Recommit preserves RO;
     * removing a middle page splits the overlay and clears the freed hole. */
    CHECK(!memory_svc(0x02,(uintptr_t)(g_alias+4*page),2*page,1));
    CHECK(!physical(0x2c,g_alias+4*page,2*page));no_write(g_alias+4*page);
    check_span((uintptr_t)(g_alias+4*page),(uintptr_t)(g_alias+4*page),2*page,5,1);
#ifndef DM_TEST_FILE_BACKING
    fail_madvise_once=1;CHECK(physical(0x2d,g_alias,6*page));
    no_access(g_alias+page);no_write(g_alias+4*page);filled(g_alias+4*page,2*page,0x44);
    arm_mprotect_failure(g_alias+4*page,page,PROT_NONE);
    CHECK(physical(0x2d,g_alias+4*page,page));disarm_mprotect_failure();no_write(g_alias+4*page);
#endif
    CHECK(!physical(0x2d,g_alias+4*page,page));no_access(g_alias+4*page);
    check_span((uintptr_t)(g_alias+5*page),(uintptr_t)(g_alias+5*page),page,5,1);
    CHECK(!physical(0x2c,g_alias+4*page,page));filled(g_alias+4*page,page,0);
    check_span((uintptr_t)(g_alias+4*page),(uintptr_t)(g_alias+4*page),page,5,3);
    CHECK(!physical(0x2d,g_alias,8*page));CHECK(g_npermission==0);

    CHECK(!physical(0x2c,g_alias,4*page));memset(g_alias,0x51,4*page);
    CHECK(!memory_svc(0x02,(uintptr_t)g_alias,4*page,1));
    CHECK(!physical(0x2d,g_alias+page,page));CHECK(g_npermission==2);
    check_span((uintptr_t)g_alias,(uintptr_t)g_alias,page,5,1);
    check_span((uintptr_t)(g_alias+page),(uintptr_t)(g_alias+page),page,0,0);
    check_span((uintptr_t)(g_alias+2*page),(uintptr_t)(g_alias+2*page),2*page,5,1);
    CHECK(!physical(0x2c,g_alias+page,page));filled(g_alias+page,page,0);
    filled(g_alias,page,0x51);filled(g_alias+2*page,2*page,0x51);
    CHECK(!memory_svc(0x02,(uintptr_t)g_alias,4*page,3));CHECK(g_npermission==0);
    check_span((uintptr_t)g_alias,(uintptr_t)g_alias,4*page,5,3);
    CHECK(!physical(0x2d,g_alias,8*page));CHECK(g_npermission==0);

    /* Invalid ranges and a full table fail before exposing host pages. Save
     * and restore the full ledger rather than abandoning live allocations. */
    CHECK(physical(0x2c,g_alias+1,page));CHECK(physical(0x2c,g_alias,page-1));
    CHECK(physical(0x2c,g_alias,0));CHECK(physical(0x2c,(void *)UINTPTR_MAX,page));
    static unsigned char saved[sizeof g_map];memcpy(saved,g_map,sizeof g_map);int saved_count=g_nmap;
    g_nmap=MAX_MAP;
    for(int i=0;i<MAX_MAP;i++){g_map[i].base=0x6000000000000000ull+(uint64_t)i*page;g_map[i].size=page;g_map[i].src=0;g_map[i].state=0xB;}
    CHECK(physical(0x2c,g_alias+6*page,page));CHECK(g_nmap==MAX_MAP);no_access(g_alias+6*page);
    memcpy(g_map,saved,sizeof g_map);g_nmap=saved_count;

    CHECK(!physical(0x2c,g_alias,4*page));memset(g_alias,0x52,4*page);
    memcpy(saved,g_map,sizeof g_map);saved_count=g_nmap;
    for(int i=g_nmap;i<MAX_MAP;i++){g_map[i].base=0x6000000000000000ull+(uint64_t)i*page;g_map[i].size=page;g_map[i].src=0;g_map[i].state=0xB;}
    g_nmap=MAX_MAP;
    CHECK(physical(0x2d,g_alias+page,page));CHECK(g_nmap==MAX_MAP);filled(g_alias,4*page,0x52);
    memcpy(g_map,saved,sizeof g_map);g_nmap=saved_count;
    CHECK(!physical(0x2d,g_alias,8*page));

    /* Stack copy-back owns a live, writable source until exact unmap. */
    uint8_t *destination=g_stack+page;
    CHECK(!memory_svc(0x04,(uintptr_t)destination,(uintptr_t)source,2*page));
    check_span((uintptr_t)destination,(uintptr_t)destination,2*page,0xB,3);
    check_span((uintptr_t)source,(uintptr_t)source,2*page,5,0);
    CHECK(memory_svc(0x02,(uintptr_t)source,2*page,0));
    CHECK(memory_svc(0x04,(uintptr_t)(g_stack+4*page),(uintptr_t)source,page));
    CHECK(memory_svc(0x05,(uintptr_t)destination,(uintptr_t)(source+page),2*page));
    CHECK(memory_svc(0x05,(uintptr_t)destination,(uintptr_t)source,page));
    memset(destination,0x91,2*page);
    CHECK(!memory_svc(0x05,(uintptr_t)destination,(uintptr_t)source,2*page));filled(source,2*page,0x91);
#ifdef DM_LINUX_SPARSE_STACK_COPY
    /* The neighbouring live stack and the borrowed source must never be
     * discarded. A failed reclaim leaves stale bytes at the next MapMemory. */
    unsigned char pages[2]={1,1};
    CHECK(!mincore(destination,2*page,pages)&&!(pages[0]&1)&&!(pages[1]&1));
    CHECK(!memory_svc(0x04,(uintptr_t)(destination+2*page),(uintptr_t)(source+2*page),page));
    memset(source,0,2*page);source[2*page-1]=0x37;
    CHECK(!memory_svc(0x04,(uintptr_t)destination,(uintptr_t)source,2*page));
    filled(destination,2*page-1,0);CHECK(destination[2*page-1]==0x37);
    destination[1]=0x45;destination[2*page-1]=0;
    fail_madvise_once=1;
    CHECK(!memory_svc(0x05,(uintptr_t)destination,(uintptr_t)source,2*page));
    CHECK(!fail_madvise_once&&source[1]==0x45&&source[2*page-1]==0);
    memset(source,0,2*page);
    CHECK(!memory_svc(0x04,(uintptr_t)destination,(uintptr_t)source,2*page));
    filled(destination,2*page,0);
    CHECK(!memory_svc(0x05,(uintptr_t)destination,(uintptr_t)source,2*page));
    filled(destination+2*page,page,0x61);
    CHECK(!memory_svc(0x05,(uintptr_t)(destination+2*page),(uintptr_t)(source+2*page),page));
#endif
    /* Released stack pages may retain host RW protection, but their guest
     * ledger is Free. They cannot masquerade as an external host allocation. */
    CHECK(memory_svc(0x04,(uintptr_t)(g_stack+4*page),(uintptr_t)destination,2*page));
    CHECK(!memory_svc(0x02,(uintptr_t)source,2*page,0));
    CHECK(memory_svc(0x04,(uintptr_t)destination,(uintptr_t)source,2*page));
    CHECK(!memory_svc(0x02,(uintptr_t)source,2*page,3));
    CHECK(memory_svc(0x04,UINTPTR_MAX-page+1,(uintptr_t)source,2*page));
    CHECK(memory_svc(0x04,(uintptr_t)g_stack,(uintptr_t)source,SIZE_MAX));

    /* The host's guest-thread bridge supplies an aligned_alloc stack outside
     * the SVC heap. Rejecting all such pages aborts actual SDK thread creation. */
    uint8_t *host_stack=aligned_alloc(page,2*page);CHECK(host_stack);
    memset(host_stack,0x64,2*page);
    CHECK(!memory_svc(0x04,(uintptr_t)destination,(uintptr_t)host_stack,2*page));
    CHECK(memory_svc(0x04,(uintptr_t)(g_stack+4*page),(uintptr_t)host_stack,page));
    memset(destination,0x65,2*page);
    CHECK(!memory_svc(0x05,(uintptr_t)destination,(uintptr_t)host_stack,2*page));filled(host_stack,2*page,0x65);
    CHECK(!mprotect(host_stack,2*page,PROT_READ));
    CHECK(memory_svc(0x04,(uintptr_t)destination,(uintptr_t)host_stack,2*page));
    CHECK(!mprotect(host_stack,2*page,PROT_NONE));
    CHECK(memory_svc(0x04,(uintptr_t)destination,(uintptr_t)host_stack,2*page));
    CHECK(!mprotect(host_stack,2*page,PROT_READ|PROT_WRITE));free(host_stack);

    blocked_call blocked={0};blocked.address=(uintptr_t)g_alias;expect_map_lock_blocks(&blocked,query_call);
    blocked_call mapping={0};mapping.address=(uintptr_t)(g_alias+7*page);mapping.size=page;
    expect_map_lock_blocks(&mapping,physical_call);CHECK(!mapping.result);
    check_span((uintptr_t)(g_alias+7*page),(uintptr_t)(g_alias+7*page),page,5,3);
    CHECK(!physical(0x2d,g_alias+7*page,page));
#ifdef DM_TEST_FILE_BACKING
    if(pools){dm_linux_alias_pools_destroy(&g_alias_pools);}
    CHECK(!close(g_alias_backing.fd));CHECK(!rmdir(directory));
#endif
    CHECK(!munmap(address_space,32*page));
    printf("PHYSICAL_MEMORY_OK checks=%u boundaries_overlap_holes_capacity_permissions_lock_failures=1\n",atomic_load(&checks));
}
