// INPUT: One prepared native module, including a possibly partial last page.
// OUTPUT: Private file prefix and anonymous tail with identical initial bytes.
// POS: Linux module backing; relocations cannot change the input file.
#pragma once
#include "sparse_copy.h"
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

static inline void *dm_linux_module_file_map(const char *path,size_t file_limit,size_t *size,size_t *file_prefix) {
    int fd=open(path,O_RDONLY|O_CLOEXEC|O_NOFOLLOW);
    if(fd<0)return MAP_FAILED;
    struct stat st;
    if(fstat(fd,&st)){int error=errno;close(fd);errno=error;return MAP_FAILED;}
    long page=sysconf(_SC_PAGESIZE);
    if(!S_ISREG(st.st_mode)||st.st_size<=0||(uintmax_t)st.st_size>SIZE_MAX-0x3fff||
       page<=0||page>0x4000||(page&(page-1))){
        close(fd);errno=EINVAL;return MAP_FAILED;
    }
    size_t length=((size_t)st.st_size+0x3fff)&~(size_t)0x3fff;
    void *image=mmap(NULL,length,PROT_READ|PROT_WRITE,MAP_PRIVATE|MAP_ANONYMOUS,-1,0);
    if(image==MAP_FAILED){int error=errno;close(fd);errno=error;return MAP_FAILED;}
    /* A page shared with writable data must use anonymous backing. Copy that
     * page and the entire remaining image, leaving bytes past EOF zero-filled. */
    size_t limit=file_limit<(size_t)st.st_size?file_limit:(size_t)st.st_size;
    size_t prefix=limit&~((size_t)page-1);
    if(prefix&&mmap(image,prefix,PROT_READ|PROT_WRITE,MAP_PRIVATE|MAP_FIXED,fd,0)==MAP_FAILED)goto failed;
    /* Direct pread would dirty every zero-filled page of a prepared BSS.
     * Stage a bounded chunk; short reads and an unaligned EOF are legal. */
    unsigned char block[16384];
    for(size_t at=prefix;at<(size_t)st.st_size;){
        size_t n=(size_t)st.st_size-at;
        ssize_t got=pread(fd,block,n<sizeof block?n:sizeof block,(off_t)at);
        if(got<0&&errno==EINTR)continue;
        if(got<=0){if(!got)errno=EIO;goto failed;}
        dm_linux_copy_changed_pages((unsigned char *)image+at,block,(size_t)got);
        at+=(size_t)got;
    }
    close(fd);*size=length;*file_prefix=prefix;
    return image;
failed:
    {int error=errno;munmap(image,length);close(fd);errno=error;return MAP_FAILED;}
}
