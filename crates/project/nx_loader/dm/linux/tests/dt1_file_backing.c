// Exercise a retired tile's address as part of a larger, coalesced allocation.
#include "../d2r/tile_backing_pages.h"
#include <assert.h>

int main(int argc,char **argv) {
    assert(argc==2);
    size_t page=(size_t)sysconf(_SC_PAGESIZE),bytes=5*page;
    uint8_t *base=mmap(NULL,bytes,PROT_READ|PROT_WRITE,MAP_PRIVATE|MAP_ANONYMOUS,-1,0);
    assert(base!=MAP_FAILED);
    DmLinuxAliasBacking file;
    assert(!dm_linux_alias_backing_init(&file,argv[1],base,bytes));
    memset(base,0x4b,bytes);
    memset(base+3*page,0xbe,page);

    assert(!dm_dt1_map_pages(&file,(uintptr_t)base+page,2*page));
    for(size_t i=page;i<3*page;i++)assert(base[i]==0x4b);
    base[page+5]=0xa7;
    unsigned char disk;
    assert(pread(file.fd,&disk,1,(off_t)page+5)==1&&disk==0x4b);
    assert(base[page+5]==0xa7);
    assert(!dm_dt1_retire_pages(&file,(uintptr_t)base+page,2*page));
    for(size_t i=page;i<3*page;i++)assert(!base[i]);
    assert(base[page-1]==0x4b&&base[3*page]==0xbe);

    memset(base,0x9e,4*page);
    assert(!dm_dt1_map_pages(&file,(uintptr_t)base+2*page,page));
    for(size_t i=0;i<4*page;i++)assert(base[i]==0x9e);
    assert(!dm_dt1_retire_pages(&file,(uintptr_t)base+2*page,page));
    assert(base[2*page-1]==0x9e&&base[3*page]==0x9e&&base[4*page]==0x4b);
    assert(pread(file.fd,&disk,1,(off_t)2*page)==1&&!disk);
    assert(!munmap(base,bytes)&&!close(file.fd));
    puts("DT1_FILE_BACKING_OK private_write retire coalesced_reuse remap neighbors");
    return 0;
}
