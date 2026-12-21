// INPUT: Production thread-handle SVCs racing CloseHandle on synthetic objects.
// OUTPUT: Every query/update waits for G and returns copied values or bad-handle.
// POS: AArch64 Linux CPU fixture; no guest code, GPU or device access.
#include "../../host/dm.h"
#include <stdatomic.h>
#include <time.h>

struct dm_flags g_flag;
uint64_t g_t0_ns;
module_t g_mod[MAX_MOD];int g_nmod;
static unsigned checks;
#define CHECK(x) do { checks++;if(!(x)){fprintf(stderr,"thread handle query failed line %d: %s\n",__LINE__,#x);exit(1);} } while(0)
uint64_t now_ns(void) { struct timespec t;clock_gettime(CLOCK_MONOTONIC,&t);return (uint64_t)t.tv_sec*1000000000+t.tv_nsec; }
uint64_t guest_ns(void) { return now_ns(); }
int dm_detclock_enabled(void) { return 0; }
void dm_prof_add(int id,uint64_t ns,uint64_t bytes) { (void)id;(void)ns;(void)bytes; }
void dm_thread_enter(uint64_t entry,uint64_t argument,uint64_t stack) { (void)entry;(void)argument;(void)stack;abort(); }
void crash_thread_init(void) {}
void guest_thread_init(void) {}
_Noreturn void dm_thread_exit_host(void) { pthread_exit(NULL); }
void *guest_sym(const char *name) { (void)name;return NULL; }
uintptr_t *dm_linux_slots(void) { static _Thread_local uintptr_t slots[8];return slots; }

#ifndef DM_TEST_HLE_THREAD_SOURCE
#define DM_TEST_HLE_THREAD_SOURCE "../../host/hle_thread.c"
#endif
#include DM_TEST_HLE_THREAD_SOURCE

typedef struct { int number;uint64_t regs[31];thr_t *current;pid_t tid;_Atomic int ready,done; } query;
static void request(query *q,int number,uint32_t handle) {
    *q=(query){.number=number};
    switch(number) {
    case 0x0c:case 0x25:q->regs[1]=handle;break;
    case 0x0e:q->regs[2]=handle;break;
    case 0x0d:q->regs[0]=handle;q->regs[1]=17;break;
    case 0x0f:q->regs[0]=handle;q->regs[1]=1;q->regs[2]=3;break;
    case 0x10:pthread_mutex_lock(&G);q->current=h_peek(handle,O_THREAD);pthread_mutex_unlock(&G);break;
    default:abort();
    }
}
static void *run_query(void *opaque) {
    query *q=opaque;if(q->current&&pthread_setspecific(g_keythr,q->current))abort();
    q->tid=host_thread_id();
    atomic_store(&q->ready,1);
    if(!svc_thread(q->number,q->regs))abort();
    if(q->current&&pthread_setspecific(g_keythr,NULL))abort();
    atomic_store(&q->done,1);return NULL;
}
static uint32_t object(void) {
    thr_t *t=calloc(1,sizeof *t);CHECK(t);cond_init(&t->cv);
    t->exited=t->started=1;t->prio=44;t->core=2;t->mask=7;t->id=0x1234;
    pthread_mutex_lock(&G);t->handle=h_new(O_THREAD,t);t->all=g_all;g_all=t;
    uint32_t handle=t->handle;pthread_mutex_unlock(&G);return handle;
}
static void success_values(const query *q) {
    if(q->number==0x10){CHECK(q->regs[0]==2);return;}
    CHECK(q->regs[0]==0);
    if(q->number==0x0c)CHECK(q->regs[1]==44);
    if(q->number==0x0e)CHECK(q->regs[1]==2&&q->regs[2]==7);
    if(q->number==0x25)CHECK(q->regs[1]==0x1234);
}
int main(void) {
    CHECK(host_thread_id()==getpid());
    CHECK(!pthread_key_create(&g_keythr,NULL));
    const int operations[]={0x0c,0x0d,0x0e,0x0f,0x10,0x25};
    for(size_t i=0;i<sizeof operations/sizeof operations[0];i++) {
        uint32_t handle=object();query ordinary;request(&ordinary,operations[i],handle);
        if(ordinary.current)CHECK(!pthread_setspecific(g_keythr,ordinary.current));
        CHECK(svc_thread(ordinary.number,ordinary.regs));success_values(&ordinary);
        if(ordinary.current)CHECK(!pthread_setspecific(g_keythr,NULL));
        if(ordinary.number==0x0d){uint64_t regs[31]={0,handle};CHECK(svc_thread(0x0c,regs)&&regs[0]==0&&regs[1]==17);}
        if(ordinary.number==0x0f){uint64_t regs[31]={0,0,handle};CHECK(svc_thread(0x0e,regs)&&regs[0]==0&&regs[1]==1&&regs[2]==3);}
        query concurrent;request(&concurrent,operations[i],handle);
        pthread_mutex_lock(&G);pthread_t reader;CHECK(!pthread_create(&reader,NULL,run_query,&concurrent));
        uint64_t deadline=now_ns()+1000000000;
        while(!atomic_load(&concurrent.ready)&&now_ns()<deadline)sched_yield();
        CHECK(atomic_load(&concurrent.ready));
        CHECK(concurrent.tid>0&&concurrent.tid!=getpid());
        /* An unlocked old query completes while G is held. The corrected
         * path must remain blocked until the handle table can be accessed. */
        deadline=now_ns()+100000000;
        while(!atomic_load(&concurrent.done)&&now_ns()<deadline){struct timespec delay={0,1000000};nanosleep(&delay,NULL);}
        CHECK(!atomic_load(&concurrent.done));pthread_mutex_unlock(&G);
        /* The current thread itself retains its object until it returns.
         * Only foreign-handle queries may race that object's final close. */
        if(concurrent.current){CHECK(!pthread_join(reader,NULL));success_values(&concurrent);}
        uint64_t close_regs[31]={handle};CHECK(svc_thread(0x16,close_regs)&&!close_regs[0]);
        if(concurrent.current)continue;
        CHECK(!pthread_join(reader,NULL));
        CHECK(atomic_load(&concurrent.done)&&(concurrent.regs[0]==0||concurrent.regs[0]==R_BAD_HANDLE));
        query closed;request(&closed,operations[i],handle);
        CHECK(svc_thread(closed.number,closed.regs)&&closed.regs[0]==R_BAD_HANDLE);
    }
    CHECK(!g_all);CHECK(!pthread_key_delete(g_keythr));
    printf("THREAD_HANDLE_QUERIES_OK checks=%u locked_queries_updates_and_close=1\n",checks);
}
