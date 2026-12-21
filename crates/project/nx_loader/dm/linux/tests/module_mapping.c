// INPUT: Owned temporary module fixture, private relocation and RX sealing.
// OUTPUT: Unchanged input, anonymous writable data, and zero-filled trailer.
// POS: Loader storage regression; no game resources or GPU required.
#include "../module_mapping.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc,char **argv) {
    assert(argc==2);
    char path[1024];assert(snprintf(path,sizeof path,"%s/module-XXXXXX",argv[1])<(int)sizeof path);
    int fd=mkstemp(path);assert(fd>=0);assert(!ftruncate(fd,0x8000));
    unsigned char value=0x5a;assert(pwrite(fd,&value,1,1234)==1);
    size_t size=0,prefix=0,page=(size_t)sysconf(_SC_PAGESIZE);
    unsigned char *image=dm_linux_module_file_map(path,SIZE_MAX,&size,&prefix);
    assert(image!=MAP_FAILED&&size==0x8000&&prefix==size&&image[1234]==0x5a&&image[0x7fff]==0);
    image[1234]=0xa5;assert(pread(fd,&value,1,1234)==1&&value==0x5a);
    assert(!mprotect(image,0x4000,PROT_READ|PROT_EXEC)&&image[1234]==0xa5);
    assert(!munmap(image,size));
    /* With an unaligned data boundary, keep its entire host page anonymous.
     * DONTNEED restores zeroes for anonymous pages and input bytes for files. */
    value=0x5a;assert(pwrite(fd,&value,1,page+7)==1);
    image=dm_linux_module_file_map(path,page+3,&size,&prefix);
    assert(image!=MAP_FAILED&&prefix==page&&image[1234]==0x5a&&image[page+7]==0x5a);
    assert(!madvise(image+page,page,MADV_DONTNEED)&&image[page+7]==0);
    assert(pread(fd,&value,1,page+7)==1&&value==0x5a);
    assert(!munmap(image,size));
    assert(!ftruncate(fd,0x7001));value=0x69;assert(pwrite(fd,&value,1,0x7000)==1);
    image=dm_linux_module_file_map(path,SIZE_MAX,&size,&prefix);
    assert(image!=MAP_FAILED&&size==0x8000&&prefix==(0x7001&~(page-1))&&image[0x7000]==0x69);
    for(size_t i=0x7001;i<size;i++)assert(image[i]==0);
    image[0x7000]=0x96;assert(pread(fd,&value,1,0x7000)==1&&value==0x69);
    assert(!mprotect(image,0x8000,PROT_READ|PROT_EXEC)&&image[0x7000]==0x96);
    for(size_t i=0x7001;i<size;i++)assert(image[i]==0);
    assert(!munmap(image,size));
    assert(!ftruncate(fd,113));value=0x37;assert(pwrite(fd,&value,1,112)==1);
    image=dm_linux_module_file_map(path,SIZE_MAX,&size,&prefix);
    assert(image!=MAP_FAILED&&size==0x4000&&prefix==0&&image[112]==0x37);
    for(size_t i=113;i<size;i++)assert(image[i]==0);
    assert(!mprotect(image,size,PROT_READ|PROT_EXEC)&&image[112]==0x37);
    assert(!munmap(image,size));
    /* Zero runs cross several staging buffers. Include an unaligned last
     * byte and nonzero bytes immediately on either side of a chunk edge. */
    assert(!ftruncate(fd,0)&&!ftruncate(fd,0x18003));
    const unsigned char pair[]={0x17,0x82};
    assert(pwrite(fd,pair,2,page+0x3fff)==2&&pwrite(fd,pair,2,0x18001)==2);
    image=dm_linux_module_file_map(path,page+1,&size,&prefix);
    assert(image!=MAP_FAILED&&size==0x1c000&&prefix==page);
    for(size_t i=page;i<size;i++){
        unsigned expected=i==page+0x3fff||i==0x18001?0x17:i==page+0x4000||i==0x18002?0x82:0;
        assert(image[i]==expected);
    }
    /* No stores to equal pages, including a short final comparison. */
    unsigned char *same=mmap(NULL,size,PROT_READ,MAP_PRIVATE|MAP_ANONYMOUS,-1,0);
    assert(same!=MAP_FAILED);
    dm_linux_copy_changed_pages(same,image+page+0x4001,0x18000-page-0x4001);
    assert(!munmap(same,size)&&!munmap(image,size));
    assert(!ftruncate(fd,0));size=7;prefix=8;errno=0;
    assert(dm_linux_module_file_map(path,SIZE_MAX,&size,&prefix)==MAP_FAILED&&errno==EINVAL&&size==7&&prefix==8);
    assert(!close(fd)&&!unlink(path));
    puts("private module mapping preserves input, RX sealing and zero-filled trailer; empty files rejected");
    return 0;
}
