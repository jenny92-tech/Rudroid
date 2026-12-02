// INPUT: Production SetHeapSize on synthetic anonymous guest heap pages.
// OUTPUT: Shrink drops resident old pages, growth zero-fills, failures preserve state.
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
static unsigned checks;
static int fail_madvise_once;
static _Atomic int pause_madvise,madvise_entered,release_madvise;
static uintptr_t fail_mprotect_address;
static size_t fail_mprotect_length;
static int fail_mprotect_protection;
#define CHECK(x) do { checks++;if(!(x)){fprintf(stderr,"linux heap reclaim failed line %d: %s\n",__LINE__,#x);exit(1);} } while(0)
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
    if(advice==MADV_DONTNEED && atomic_load(&pause_madvise)) {
        atomic_store(&madvise_entered,1);
        while(!atomic_load(&release_madvise))sched_yield();
    }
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

typedef struct {uint64_t base,size;uint32_t state,permission;} span;

static uint64_t set_heap(uint64_t size) {
    uint64_t regs[31]={0,size};svc_dispatch(0x01,regs,0);return regs[0];
}
static span query(uint64_t address) {
    uint64_t info[9]={0};uint64_t regs[31]={(uintptr_t)info,0,address};
    CHECK(!svc_dispatch(0x06,regs,0)&&!regs[0]);
    return (span){info[0],info[1],((uint32_t *)info)[4],((uint32_t *)info)[6]};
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

static uint64_t memory_svc(int number,uint64_t first,uint64_t second,uint64_t third) {
    uint64_t regs[31]={first,second,third};svc_dispatch(number,regs,0);return regs[0];
}
#ifndef DM_TEST_OLD_SVC
typedef struct {uint64_t address;uint8_t output[16];int result;_Atomic int ready,done;} copy_call;
static void *copy_heap(void *opaque) {
    copy_call *call=opaque;atomic_store(&call->ready,1);
    call->result=dm_guest_heap_copy(call->address,call->output,sizeof call->output);
    atomic_store(&call->done,1);return NULL;
}
static void *shrink_heap(void *opaque) {return (void *)(uintptr_t)set_heap((uintptr_t)opaque);}
#endif
int main(void) {
    long native_page=sysconf(_SC_PAGESIZE);CHECK(native_page>0);size_t page=(size_t)native_page;
    uint8_t *heap=mmap(NULL,16*page,PROT_NONE,MAP_PRIVATE|MAP_ANONYMOUS|MAP_NORESERVE,-1,0);CHECK(heap!=MAP_FAILED);
    g_as=heap;g_reserve=16*page;g_alias=NULL;g_alias_cap=0;g_stack=heap+8*page;g_stack_cap=8*page;
    g_heap=heap;g_heap_cap=8*page;g_heap_cur=0;g_nmap=0;
    CHECK(!set_heap(6*page));memset(heap,0x11,2*page);memset(heap+2*page,0x22,4*page);
    unsigned char resident[8];CHECK(!mincore(heap,6*page,resident));for(size_t i=0;i<6;i++)CHECK(resident[i]&1);
    /* Direct old-source control: protection alone does not release RAM. */
    CHECK(!set_heap(2*page));CHECK(g_heap_cur==2*page);no_access(heap+2*page);
    CHECK(!mincore(heap+2*page,4*page,resident));for(size_t i=0;i<4;i++)CHECK(!(resident[i]&1));
    span released=query((uintptr_t)(heap+2*page));CHECK(released.state==0);
    CHECK(!set_heap(6*page));
    for(size_t i=0;i<2*page;i++)CHECK(heap[i]==0x11);for(size_t i=2*page;i<6*page;i++)CHECK(heap[i]==0);
    memset(heap+2*page,0x22,4*page);

    /* A shared backing (the synthetic DMA-BUF stand-in) cannot be discarded
     * using anonymous DONTNEED semantics. Reject it without altering bytes. */
    int shared=memfd_create("svc-heap-tail",MFD_CLOEXEC);CHECK(shared>=0);CHECK(!ftruncate(shared,2*page));
    CHECK(mmap(heap+4*page,2*page,PROT_READ|PROT_WRITE,MAP_SHARED|MAP_FIXED,shared,0)==heap+4*page);
    memset(heap+4*page,0x33,2*page);CHECK(set_heap(2*page));CHECK(g_heap_cur==6*page);
    for(size_t i=4*page;i<6*page;i++)CHECK(heap[i]==0x33);
    CHECK(mmap(heap+4*page,2*page,PROT_READ|PROT_WRITE,MAP_PRIVATE|MAP_ANONYMOUS|MAP_FIXED,-1,0)==heap+4*page);
    CHECK(!close(shared));memset(heap+4*page,0x22,2*page);

    arm_mprotect_failure(heap+2*page,4*page,PROT_NONE);CHECK(set_heap(2*page));disarm_mprotect_failure();
    CHECK(g_heap_cur==6*page);for(size_t i=2*page;i<6*page;i++)CHECK(heap[i]==0x22);
    fail_madvise_once=1;CHECK(set_heap(2*page));CHECK(g_heap_cur==6*page);
    span live=query((uintptr_t)heap);CHECK(live.size==6*page&&live.state==5);
    for(size_t i=2*page;i<6*page;i++)CHECK(heap[i]==0x22);
    /* Failed growth must not change the published heap or open its tail. */
    arm_mprotect_failure(heap+6*page,page,PROT_READ|PROT_WRITE);CHECK(set_heap(7*page));disarm_mprotect_failure();
    CHECK(g_heap_cur==6*page);no_access(heap+6*page);

    /* Real permission SVCs, including a tail that cannot yet be returned. */
    CHECK(!memory_svc(0x02,(uintptr_t)(heap+4*page),2*page,1));
    CHECK(set_heap(2*page));CHECK(g_heap_cur==6*page);
    live=query((uintptr_t)(heap+4*page));CHECK(live.permission==1);CHECK(heap[4*page]==0x22);
    CHECK(!memory_svc(0x02,(uintptr_t)(heap+4*page),2*page,0));
    CHECK(set_heap(2*page));CHECK(g_heap_cur==6*page);no_access(heap+4*page);
    CHECK(!memory_svc(0x02,(uintptr_t)(heap+4*page),2*page,3));
    CHECK(!memory_svc(0x04,(uintptr_t)g_stack,(uintptr_t)(heap+4*page),2*page));
    memset(g_stack,0x77,2*page);
    CHECK(set_heap(2*page));CHECK(g_heap_cur==6*page);
    CHECK(memory_svc(0x02,(uintptr_t)(heap+4*page),2*page,0));
    CHECK(!memory_svc(0x05,(uintptr_t)g_stack,(uintptr_t)(heap+4*page),2*page));
    for(size_t i=4*page;i<6*page;i++)CHECK(heap[i]==0x77);
    CHECK(!memory_svc(0x02,(uintptr_t)heap,page,1));
    CHECK(!set_heap(2*page));CHECK(g_heap_cur==2*page);CHECK(g_npermission==1);
    CHECK(g_permission[0].base==(uintptr_t)heap&&g_permission[0].size==page);
    released=query((uintptr_t)(heap+2*page));CHECK(released.state==0);
    CHECK(!mincore(heap+2*page,4*page,resident));for(size_t i=0;i<4;i++)CHECK(!(resident[i]&1));
    for(size_t i=0;i<2*page;i++)CHECK(heap[i]==0x11);
    CHECK(!memory_svc(0x02,(uintptr_t)heap,page,3));CHECK(g_npermission==0);
    CHECK(!set_heap(6*page));for(size_t i=2*page;i<6*page;i++)CHECK(heap[i]==0);
    CHECK(set_heap(6*page+1)==0xD401);CHECK(g_heap_cur==6*page);
#ifndef DM_TEST_OLD_SVC
    /* Pause a real shrink inside DONTNEED while it owns the mapping lock.
     * A diagnostic copy must wait, then revalidate the now-freed tail. */
    pthread_t shrinker,reader;atomic_store(&pause_madvise,1);
    CHECK(!pthread_create(&shrinker,NULL,shrink_heap,(void *)(uintptr_t)(2*page)));
    while(!atomic_load(&madvise_entered))sched_yield();
    copy_call copy={0};copy.address=(uintptr_t)(heap+4*page);
    CHECK(!pthread_create(&reader,NULL,copy_heap,&copy));
    while(!atomic_load(&copy.ready))sched_yield();
    struct timespec delay={0,50000000};nanosleep(&delay,NULL);CHECK(!atomic_load(&copy.done));
    atomic_store(&release_madvise,1);void *result;
    CHECK(!pthread_join(shrinker,&result));CHECK(!result);CHECK(!pthread_join(reader,NULL));
    CHECK(atomic_load(&copy.done)&&!copy.result);CHECK(g_heap_cur==2*page);
    atomic_store(&pause_madvise,0);
    CHECK(dm_guest_heap_copy((uintptr_t)heap,copy.output,sizeof copy.output));
#endif
    CHECK(!set_heap(0));CHECK(g_npermission==0);CHECK(!set_heap(6*page));
    for(size_t i=0;i<6*page;i++)CHECK(heap[i]==0);
    CHECK(!munmap(heap,16*page));
    printf("LINUX_HEAP_RECLAIM_OK checks=%u rollback_zero_growth_residency_permissions_borrowed_stack=1\n",checks);
}
