// Soul Knight 1.2.0 SDK allocator management tables and free span payloads.
#include "../../host/dm.h"
#include "aspect_policy.h"
#include <stdatomic.h>
#include <sys/mman.h>
#include <unistd.h>

int dm_linux_guest_discard_alias_pages(uintptr_t base,size_t size);
static void (*merge_into_free_list)(void *,void **);
static size_t page_size;
static _Atomic uint64_t trimmed_bytes;

static void *clear_management_table(void *address,int value,size_t bytes) {
    uintptr_t begin=(uintptr_t)address;
    uintptr_t end=begin+bytes;
    if(value||end<begin||end>UINTPTR_MAX-page_size)return memset(address,value,bytes);
    uintptr_t first=(begin+page_size-1)&~(page_size-1),last=end&~(page_size-1);
    if(last<=first||!dm_linux_guest_discard_alias_pages(first,last-first))
        return memset(address,value,bytes);
    memset(address,0,first-begin);
    memset((void *)last,0,end-last);
    LOG("SOUL_SDK_ZERO_TABLE begin=%p bytes=%zu demand_zero=%zu",address,bytes,last-first);
    return address;
}

/* FreePages_ marks the span free before this call and the caller still owns
 * the central lock. Save the newly freed payload bounds before merging
 * invalidates the original Span. SDK Span metadata lives in its own pages. */
static void merge_released_span(void *heap,void **span_slot) {
    const uint8_t *span=*span_slot;
    uintptr_t begin;
    size_t pages;
    memcpy(&begin,span+24,sizeof begin);
    memcpy(&pages,span+32,sizeof pages);
    merge_into_free_list(heap,span_slot);
    if(pages<64||pages>SIZE_MAX/4096)return;
    size_t bytes=pages*4096;
    uintptr_t descriptor=(uintptr_t)span;
    if((descriptor>=begin&&descriptor-begin<bytes)||
       !dm_linux_guest_discard_alias_pages(begin,bytes))return;
    uint64_t total=atomic_fetch_add(&trimmed_bytes,bytes)+bytes;
    if(g_flag.dbg&&total/(4u<<20)!=(total-bytes)/(4u<<20))
        LOG("SOUL_SDK_TRIM_SPAN begin=%p bytes=%zu total=%llu",
            (void *)begin,bytes,(unsigned long long)total);
}

void soul_heap_pages_prepare(module_t *sdk) {
    const char *init=getenv("DM_SOUL_SDK_SPARSE_INIT");
    const char *free_spans=getenv("DM_SOUL_SDK_TRIM_FREE_SPANS");
    int clear=init&&!strcmp(init,"1"),trim=free_spans&&!strcmp(free_spans,"1");
    if(!clear&&!trim)return;
    long host_page=sysconf(_SC_PAGESIZE);
    if(host_page!=4096)return;
    page_size=(size_t)host_page;
    /* These two BL sites clear the page map and span-state table. The other
     * calls to memset, including the nonzero bitmap initialization, stay original. */
    static const uint32_t table_code[]={
        0xaa1a03e0,0x2a1f03e1,0xaa1903e2,0x91016276,0x941183cf,
        0xf9400a60,0x2a1f03e1,0xaa1803e2,0x941183cb,0x52800468
    };
    static const uint32_t merge_code[]={0xaa1303e0,0x926eb517,0x926eb695,0x941194d1,0xf94007e9};
    if(sdk->text_end<0xbf88c||
       (clear&&memcmp(sdk->base+0xbf864,table_code,sizeof table_code))||
       (trim&&memcmp(sdk->base+0xbf320,merge_code,sizeof merge_code)))
        die("Soul Knight SDK heap call sites differ");
    if(trim){
        merge_into_free_list=module_sym(sdk,"_ZN2nn7nlibsdk4heap14TlsHeapCentral18MergeIntoFreeList_ERPNS1_4SpanE");
        if((void *)merge_into_free_list!=sdk->base+0xc0500)
            die("Soul Knight SDK span merge target differs");
    }
    uintptr_t text=(uintptr_t)sdk->base;
    void *stubs=MAP_FAILED;
    for(size_t gap=0;gap<64u*1024*1024&&stubs==MAP_FAILED;gap+=1024*1024){
        uintptr_t hints[]={text-page_size-gap,text+sdk->size+gap};
        for(unsigned i=0;i<2;i++){
            void *mapped=mmap((void *)hints[i],page_size,PROT_READ|PROT_WRITE,
                              MAP_PRIVATE|MAP_ANONYMOUS|MAP_FIXED_NOREPLACE,-1,0);
            if(mapped==MAP_FAILED)continue;
            if((uintptr_t)mapped==hints[i]){stubs=mapped;break;}
            if(munmap(mapped,page_size))die("Soul Knight SDK unused heap stub unmap");
        }
    }
    if(stubs==MAP_FAILED){LOG("Soul Knight SDK heap patch skipped: no reachable page");return;}
    static const uint32_t jump[]={0x58000050,0xd61f0200}; /* ldr x16, #8; br x16 */
    uintptr_t targets[]={(uintptr_t)clear_management_table,(uintptr_t)merge_released_span};
    for(unsigned i=0;i<2;i++){
        uint8_t *gate=(uint8_t *)stubs+16*i;
        memcpy(gate,jump,sizeof jump);
        memcpy(gate+8,&targets[i],sizeof targets[i]);
    }
    uint32_t branches[3];
    const size_t sites[]={0xbf874,0xbf884,0xbf32c};
    for(unsigned i=0;i<3;i++)
        if(!soul_aspect_branch(text+sites[i],(uintptr_t)stubs+(i==2?16:0),&branches[i]))
            die("Soul Knight SDK heap stub out of range");
    __builtin___clear_cache(stubs,(char *)stubs+32);
    if(mprotect(stubs,page_size,PROT_READ|PROT_EXEC))die("Soul Knight SDK heap stub seal");
    void *code=(void *)((text+sites[0])&~(page_size-1));
    if(mprotect(code,page_size,PROT_READ|PROT_WRITE))die("Soul Knight SDK heap text prepare");
    for(unsigned i=0;i<3;i++)if(i==2?trim:clear){
        uint32_t link=branches[i]|0x80000000u;
        memcpy(sdk->base+sites[i],&link,sizeof link);
    }
    __builtin___clear_cache(code,(char *)code+page_size);
    if(mprotect(code,page_size,PROT_READ|PROT_EXEC))die("Soul Knight SDK heap text seal");
    LOG("SOUL_SDK_HEAP_PAGES sparse_init=%d trim_free_spans=%d",clear,trim);
}
