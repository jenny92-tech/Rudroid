// Keep DT1 payload pages at the guest address until its cache entry retires.
#pragma once
#include "../alias_backing.h"

static inline void *dm_dt1_anonymous(uintptr_t start,size_t bytes) {
    return mmap((void *)start,bytes,PROT_READ|PROT_WRITE,
                MAP_FIXED|MAP_PRIVATE|MAP_ANONYMOUS|MAP_NORESERVE,-1,0);
}

static inline int dm_dt1_file_io(int fd,void *address,size_t bytes,off_t offset,int write) {
    uint8_t *cursor=address;
    while(bytes){
        ssize_t n=write?pwrite(fd,cursor,bytes,offset):pread(fd,cursor,bytes,offset);
        if(n<0&&errno==EINTR)continue;
        if(n<=0){if(!n)errno=EIO;return -1;}
        cursor+=n;bytes-=(size_t)n;offset+=n;
    }
    return 0;
}

/* A failed fixed mapping can have discarded the destination. After a full
 * write, the file is also the rollback copy until the mapping is installed. */
static inline int dm_dt1_map_pages(DmLinuxAliasBacking *file,uintptr_t start,size_t bytes) {
    size_t offset;
    if(dm_linux_alias_backing_range(file,(void *)start,bytes,&offset)||
       dm_linux_alias_backing_admit(file,bytes)||
       dm_dt1_file_io(file->fd,(void *)start,bytes,(off_t)offset,1))return -1;
    if(mmap((void *)start,bytes,PROT_READ|PROT_WRITE,MAP_FIXED|MAP_PRIVATE,
            file->fd,(off_t)offset)!=MAP_FAILED)return 0;
    int error=errno;
    if(dm_dt1_anonymous(start,bytes)==MAP_FAILED||
       dm_dt1_file_io(file->fd,(void *)start,bytes,(off_t)offset,0))return -2;
    errno=error;
    return -1;
}

static inline int dm_dt1_retire_pages(DmLinuxAliasBacking *file,uintptr_t start,size_t bytes) {
    size_t offset;
    if(dm_linux_alias_backing_range(file,(void *)start,bytes,&offset)||
       dm_dt1_anonymous(start,bytes)==MAP_FAILED)return -1;
    /* Reuse is safe as soon as the file view is gone. Hole punching limits
     * disk usage and can fail independently of the guest allocation. */
    return fallocate(file->fd,FALLOC_FL_PUNCH_HOLE|FALLOC_FL_KEEP_SIZE,
                     (off_t)offset,(off_t)bytes)?1:0;
}
