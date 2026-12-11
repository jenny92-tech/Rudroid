// Opt-in private file backing for completed 94012 classic DT1 cache entries.
#include "tile_backing.h"
#if defined(DM_LINUX_GFX) && defined(DM_LINUX_GAME_94012)
#include "tile_backing_pages.h"
#include <time.h>

enum { DT1_POOL_LIMIT=250*1024*1024, DT1_MIN_BYTES=64*1024, DT1_MAX_PAGES=DT1_POOL_LIMIT/4096 };
enum { DT1_INIT, DT1_ALLOCATE, DT1_FREE, DT1_RESET, DT1_SYNC, DT1_ASYNC, DT1_HOOK_COUNT };
typedef struct { uintptr_t owner,start; size_t bytes; } Dt1Extent;

int dm_linux_guest_heap_contains(uint64_t,uint64_t);
static struct {
    module_t *main;
    const char *directory;
    uintptr_t arena;
    uint32_t calls[DT1_HOOK_COUNT];
    pthread_mutex_t lock;
    pthread_cond_t flush;
    DmLinuxAliasBacking file;
    int flush_started,flush_pending,diagnostics;
    size_t count,live,mapped,retired,reused,reused_pages,resets,failures;
    size_t mapped_bytes,retired_bytes;
    Dt1Extent entries[DT1_POOL_LIMIT/DT1_MIN_BYTES];
    uint8_t retired_page[DT1_MAX_PAGES];
} dt1={.lock=PTHREAD_MUTEX_INITIALIZER,.flush=PTHREAD_COND_INITIALIZER,.file={.fd=-1}};

static uint32_t dt1_u32(const void *address) {
    uint32_t value;
    memcpy(&value,address,sizeof value);
    return value;
}

static void dt1_event(const char *phase) {
    if(dt1.diagnostics)
        fprintf(stderr,"LINUX_DT1_BACKING phase=%s live=%zu live_bytes=%zu mapped=%zu mapped_bytes=%zu retired=%zu retired_bytes=%zu reused=%zu reused_pages=%zu resets=%zu failures=%zu\n",
                phase,dt1.count,dt1.live,dt1.mapped,dt1.mapped_bytes,dt1.retired,
                dt1.retired_bytes,dt1.reused,dt1.reused_pages,dt1.resets,dt1.failures);
}

/* A disk flush can wait behind the SD card. Run it outside the native cache
 * callbacks and never invalidate private pages after the guest can write. */
static void *dt1_flush_worker(void *unused) {
    (void)unused;
    pthread_mutex_lock(&dt1.lock);
    for(;;){
        while(!dt1.flush_pending)pthread_cond_wait(&dt1.flush,&dt1.lock);
        pthread_mutex_unlock(&dt1.lock);
        struct timespec delay={.tv_nsec=150000000};
        nanosleep(&delay,NULL);
        pthread_mutex_lock(&dt1.lock);
        dt1.flush_pending=0;
        int fd=dt1.file.fd<0?-1:fcntl(dt1.file.fd,F_DUPFD_CLOEXEC,0);
        pthread_mutex_unlock(&dt1.lock);
        if(fd>=0){
            if(!fdatasync(fd))posix_fadvise(fd,0,0,POSIX_FADV_DONTNEED);
            close(fd);
        }
        pthread_mutex_lock(&dt1.lock);
    }
    return NULL;
}

static void dt1_publish(void *data,size_t bytes,const char *phase) {
    if(!data||bytes<DT1_MIN_BYTES||bytes>DT1_POOL_LIMIT)return;
    int saved_errno=errno;
    uintptr_t owner=(uintptr_t)data;
    pthread_mutex_lock(&dt1.lock);
    DmLinuxAliasBacking *file=&dt1.file;
    uintptr_t base=(uintptr_t)file->base;
    if(file->fd<0||owner<base+16||bytes>file->size||owner-base>file->size-bytes)goto done;
    uintptr_t start=(owner+file->page-1)&~(file->page-1);
    uintptr_t end=(owner+bytes)&~(file->page-1);
    if(end<=start||dt1.count==sizeof(dt1.entries)/sizeof(*dt1.entries))goto done;

    uint64_t block;
    memcpy(&block,(const void *)(owner-8),sizeof block);
    if((block&1)||(block&~UINT64_C(3))<bytes||(block&~UINT64_C(3))-bytes>32)goto done;
    const uint8_t *header=data;
    uint32_t tiles=dt1_u32(header+268),directory=dt1_u32(header+272);
    if(dt1_u32(header)!=7||dt1_u32(header+4)!=6||directory<276||directory>=bytes||
       !tiles||tiles>(bytes-directory)/96)goto done;
    for(size_t i=0;i<dt1.count;i++){
        Dt1Extent e=dt1.entries[i];
        if(e.start<end&&start<e.start+e.bytes)goto done;
    }

    size_t span=end-start;
    int result=dm_dt1_map_pages(file,start,span);
    if(result==-2)die("94012 DT1 backing could not restore a completed buffer errno=%d",errno);
    if(result){
        if(!dt1.failures++)fprintf(stderr,"LINUX_DT1_BACKING retained anonymous payload errno=%d\n",errno);
        goto done;
    }
    dt1.entries[dt1.count++]=(Dt1Extent){owner,start,span};
    dt1.live+=span;dt1.mapped_bytes+=span;dt1.mapped++;
    dt1.flush_pending=1;
    pthread_cond_signal(&dt1.flush);
    dt1_event(phase);
done:
    pthread_mutex_unlock(&dt1.lock);
    errno=saved_errno;
}

/* The two reviewed completion paths still own the payload exclusively.
 * Both publish its ready state only after these callbacks return. */
static unsigned dt1_sync(void *stream,void *data,size_t *bytes,
                         unsigned (*read)(void *,void *,size_t *)) {
    size_t requested=*bytes;
    unsigned result=read(stream,data,bytes);
    if((result&1)&&*bytes==requested)dt1_publish(data,requested,"sync");
    return result;
}

static void *dt1_async(unsigned status,uintptr_t *request) {
    if(status==1&&request&&request[0]){
        uintptr_t *result=(uintptr_t *)request[0];
        dt1_publish((void *)result[1],result[2],"async");
    }
    return ((void *(*)(void))(dt1.main->base+0xe018a4))();
}

static uintptr_t dt1_init(uintptr_t arena,uintptr_t first,size_t bytes) {
    uintptr_t result=((uintptr_t (*)(uintptr_t,uintptr_t,size_t))(dt1.main->base+0x1b633f0))(arena,first,bytes);
    /* The original arena has a 0x1b90-byte control header. */
    int saved_errno=errno;
    size_t capacity=bytes+0x1b90;
    pthread_mutex_lock(&dt1.lock);
    if(dt1.file.fd>=0||dt1.count)die("94012 DT1 backing arena initialized before reset");
    if(first==arena+0x1b90&&capacity>=64*1024*1024&&capacity<=DT1_POOL_LIMIT&&
       dm_linux_guest_heap_contains(arena,capacity)){
        if(!dt1.flush_started){
            pthread_t worker;
            int rc=pthread_create(&worker,NULL,dt1_flush_worker,NULL);
            if(!rc){pthread_detach(worker);dt1.flush_started=1;}
            else fprintf(stderr,"LINUX_DT1_BACKING worker unavailable error=%d\n",rc);
        }
        if(dt1.flush_started){
            if(!dm_linux_alias_backing_init(&dt1.file,dt1.directory,(void *)arena,capacity)){
                dt1.arena=arena;
                dt1_event("arena");
            }else fprintf(stderr,"LINUX_DT1_BACKING arena unavailable errno=%d\n",errno);
        }
    }
    pthread_mutex_unlock(&dt1.lock);
    errno=saved_errno;
    return result;
}

static void *dt1_allocate(uintptr_t arena,size_t align,size_t bytes) {
    void *result=((void *(*)(uintptr_t,size_t,size_t))(dt1.main->base+0x1b63900))(arena,align,bytes);
    if(!result||!bytes)return result;
    int saved_errno=errno;
    pthread_mutex_lock(&dt1.lock);
    if(dt1.file.fd>=0&&arena==dt1.arena){
        uintptr_t owner=(uintptr_t)result,base=(uintptr_t)dt1.file.base;
        size_t page=dt1.file.page,reused=0;
        if(owner<base||bytes>dt1.file.size||owner-base>dt1.file.size-bytes)
            die("94012 DT1 allocation outside reviewed arena");
        for(size_t i=0;i<dt1.count;i++){
            Dt1Extent e=dt1.entries[i];
            if(e.start<owner+bytes&&owner<e.start+e.bytes)
                die("94012 DT1 backing still active on a reused allocation");
        }
        if(dt1.diagnostics){
            size_t first=(owner-base)/page,last=(owner-base+bytes-1)/page;
            for(size_t i=first;i<=last;i++){
                reused+=dt1.retired_page[i];
                dt1.retired_page[i]=0;
            }
            if(reused){dt1.reused++;dt1.reused_pages+=reused;dt1_event("reuse");}
        }
    }
    pthread_mutex_unlock(&dt1.lock);
    errno=saved_errno;
    return result;
}

/* This callback runs inside the original pool lock and before TLSF writes a
 * free-list link or merges the block with its neighbors. */
static void dt1_free(uintptr_t arena,void *owner) {
    int saved_errno=errno;
    pthread_mutex_lock(&dt1.lock);
    if(arena==dt1.arena&&owner){
        for(size_t i=0;i<dt1.count;i++)if(dt1.entries[i].owner==(uintptr_t)owner){
            Dt1Extent e=dt1.entries[i];
            int result=dm_dt1_retire_pages(&dt1.file,e.start,e.bytes);
            if(result<0)die("94012 DT1 backing could not retire pages errno=%d",errno);
            if(result>0&&!dt1.failures++)fprintf(stderr,"LINUX_DT1_BACKING retained unused disk extent errno=%d\n",errno);
            if(dt1.diagnostics)
                memset(dt1.retired_page+(e.start-(uintptr_t)dt1.file.base)/dt1.file.page,1,e.bytes/dt1.file.page);
            dt1.entries[i]=dt1.entries[--dt1.count];
            dt1.live-=e.bytes;dt1.retired_bytes+=e.bytes;dt1.retired++;
            dt1_event("free");
            break;
        }
    }
    pthread_mutex_unlock(&dt1.lock);
    errno=saved_errno;
    ((void (*)(uintptr_t,void *))(dt1.main->base+0x1b63b20))(arena,owner);
}

/* Destruction releases the entire arena through its parent allocator. Each
 * live file view has to be gone before the parent can lend out those pages. */
static void dt1_reset(void *parent,void *arena,void (*release)(void *,void *)) {
    int saved_errno=errno;
    pthread_mutex_lock(&dt1.lock);
    if((uintptr_t)arena==dt1.arena&&dt1.file.fd>=0){
        for(size_t i=0;i<dt1.count;i++){
            Dt1Extent e=dt1.entries[i];
            if(dm_dt1_anonymous(e.start,e.bytes)==MAP_FAILED)
                die("94012 DT1 backing could not reset pages errno=%d",errno);
        }
        dt1.retired+=dt1.count;dt1.retired_bytes+=dt1.live;
        close(dt1.file.fd);
        dt1.file.fd=-1;dt1.arena=0;dt1.count=0;dt1.live=0;dt1.resets++;
        memset(dt1.retired_page,0,sizeof dt1.retired_page);
        dt1_event("reset");
    }
    pthread_mutex_unlock(&dt1.lock);
    errno=saved_errno;
    release(parent,arena);
}

typedef struct { uint32_t offset,before,original,after,argument; uintptr_t target; } Dt1Hook;
static const Dt1Hook dt1_hooks[DT1_HOOK_COUNT]={
    [DT1_INIT]={0xe01c94,0xaa0003f7,0x943585d7,0xf9000f17,0,(uintptr_t)dt1_init},
    [DT1_ALLOCATE]={0xe036e4,0xaa1503e2,0x94358087,0xaa0003f9,0,(uintptr_t)dt1_allocate},
    [DT1_FREE]={0xe0508c,0xaa1403e1,0x94357aa5,0xaa1503e0,0,(uintptr_t)dt1_free},
    [DT1_RESET]={0xe01e8c,0xf9401508,0xd63f0100,0xf900029f,0xaa0803e2,(uintptr_t)dt1_reset},
    [DT1_SYNC]={0xe02800,0xf9400908,0xd63f0100,0x7200001f,0xaa0803e3,(uintptr_t)dt1_sync},
    [DT1_ASYNC]={0xe042dc,0xaa0003f3,0x97fff572,0xf9400a95,0,(uintptr_t)dt1_async},
};

static uint32_t dt1_branch(uintptr_t call,uintptr_t stub) {
    intptr_t delta=(intptr_t)stub-(intptr_t)call;
    if(delta<-(1<<27)||delta>=(1<<27))return 0;
    return 0x94000000u|((uint32_t)(delta/4)&0x03ffffffu);
}

void dm_d2r_dt1_backing_install(module_t *main) {
    const char *dir=getenv("DM_LINUX_DT1_FILE_BACKING");
    if(!dir||!*dir||strcmp(main->name,"main"))return;
    if(dir[0]!='/'||strcmp(main->build_id,"db0507f36b84200ac05f75d76ed5026f")||
       main->text_end!=0x1b786a0)die("DT1 file backing requires an absolute directory and reviewed 94012 main");
    size_t page=(size_t)sysconf(_SC_PAGESIZE);
    if(page<4096||page>65536||(page&(page-1)))die("DT1 file backing requires reviewed page geometry");
    uintptr_t base=(uintptr_t)main->base;
    for(size_t i=0;i<DT1_HOOK_COUNT;i++){
        const Dt1Hook *h=&dt1_hooks[i];
        const uint8_t *code=main->base+h->offset;
        if(dt1_u32(code-4)!=h->before||dt1_u32(code)!=h->original||dt1_u32(code+4)!=h->after)
            die("DT1 file backing call site changed at main+%#x",h->offset);
    }

    /* The exact 94012 text ends at 0x1b786a0 and rodata starts at 0x1b79000.
     * Use verified zero padding within branch reach without relying on ASLR
     * gaps. The private module mapping keeps the binary on disk pristine. */
    uint8_t *stubs=main->base+0x1b78700;
    static const uint8_t empty[24*DT1_HOOK_COUNT];
    if(memcmp(stubs,empty,sizeof empty))die("DT1 file backing call stub padding changed");
    void *stub_page=(void *)((uintptr_t)stubs&~(page-1));
    if(mprotect(stub_page,page,PROT_READ|PROT_WRITE))die("DT1 file backing call stubs write protection");
    for(size_t i=0;i<DT1_HOOK_COUNT;i++){
        const Dt1Hook *h=&dt1_hooks[i];
        uint8_t *stub=stubs+24*i;
        const uint32_t code[]={h->argument?h->argument:0xd503201f,0x58000070,0xd61f0200,0xd503201f};
        memcpy(stub,code,sizeof code);
        memcpy(stub+16,&h->target,sizeof h->target);
        dt1.calls[i]=dt1_branch(base+h->offset,(uintptr_t)stub);
        if(!dt1.calls[i])die("DT1 file backing call stub out of range");
    }
    if(mprotect(stub_page,page,PROT_READ|PROT_EXEC))die("DT1 file backing call stubs execute protection");
    __builtin___clear_cache((char *)stubs,(char *)stubs+24*DT1_HOOK_COUNT);
    for(size_t i=0;i<DT1_HOOK_COUNT;i++){
        uint8_t *code=main->base+dt1_hooks[i].offset;
        void *region=(void *)((uintptr_t)code&~(page-1));
        if(mprotect(region,page,PROT_READ|PROT_WRITE))die("DT1 file backing call site write protection");
        memcpy(code,&dt1.calls[i],sizeof dt1.calls[i]);
        if(mprotect(region,page,PROT_READ|PROT_EXEC))die("DT1 file backing call site execute protection");
        __builtin___clear_cache((char *)code,(char *)code+4);
    }
    dt1.main=main;dt1.directory=dir;
    const char *diag=getenv("D2R_DIAGNOSTICS");
    dt1.diagnostics=diag&&!strcmp(diag,"1");
}

uint32_t dm_d2r_dt1_pool_call(const module_t *main,uint32_t offset,uint32_t original) {
    if(main&&main==dt1.main){
        if(offset==dt1_hooks[DT1_ALLOCATE].offset)return dt1.calls[DT1_ALLOCATE];
        if(offset==dt1_hooks[DT1_FREE].offset)return dt1.calls[DT1_FREE];
    }
    return original;
}
#endif
