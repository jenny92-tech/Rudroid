// Reproduce the extractor/codec lifecycle without Unity, including a stream
// starting after unrelated data, output backpressure and a short first read.
#define _POSIX_C_SOURCE 200809L
#include <assert.h>
#include <fcntl.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#include <sys/types.h>

typedef struct Format Format;
typedef struct Extractor Extractor;
typedef struct Codec Codec;
typedef struct Source Source;
typedef struct {int32_t offset,size;int64_t pts;uint32_t flags;} Info;
#define API(type,name,args,call,fail) type name args;
#include "../api.h"

static int decode(const char *path,int64_t start,int64_t len,size_t track,int limit) {
    int fd=open(path,O_RDONLY);
    assert(fd>=0);
    Extractor *e=AMediaExtractor_new();
    assert(e);
    assert(AMediaExtractor_setDataSourceFd(e,fd,-1,len)<0);
    assert(AMediaExtractor_setDataSourceFd(e,fd,start,INT64_MAX)<0);
    assert(AMediaExtractor_setDataSourceFd(e,fd,start,len)==0);
    assert(lseek(fd,0,SEEK_CUR)==0);
    close(fd);
    assert(AMediaExtractor_getTrackCount(e)==2);
    assert(AMediaExtractor_selectTrack(e,track)==0);
    assert(AMediaExtractor_getSampleTrackIndex(e)==(int)track);
    assert(AMediaExtractor_seekTo(e,0,0)==0);
    Format *f=AMediaExtractor_getTrackFormat(e,track);
    const char *mime;
    assert(AMediaFormat_getString(f,"mime",&mime));
    Codec *c=AMediaCodec_createDecoderByType(mime);
    assert(c && !AMediaCodec_configure(c,f,NULL,NULL,0));
    AMediaFormat_delete(f);
    assert(!AMediaCodec_start(c));
    int frames=0;
    bool drain=false,format=false,ended=false;
    int64_t pts=-1;
    for(int i=0;i<100000 && !ended;++i) {
        if(!drain && AMediaCodec_dequeueInputBuffer(c,0)==0) {
            assert(AMediaCodec_dequeueInputBuffer(c,0)<0);
            size_t cap=0;
            uint8_t *in=AMediaCodec_getInputBuffer(c,0,&cap);
            assert(in && cap>0);
            assert(AMediaExtractor_readSampleData(e,in,0)<0);
            ssize_t size=AMediaExtractor_readSampleData(e,in,cap);
            if(size<0) {
                assert(!AMediaCodec_queueInputBuffer(c,0,0,0,0,4));
                drain=true;
            } else {
                assert(!AMediaCodec_queueInputBuffer(c,0,0,size,AMediaExtractor_getSampleTime(e),0));
                AMediaExtractor_advance(e);
            }
        }
        Info info;
        ssize_t n=AMediaCodec_dequeueOutputBuffer(c,&info,0);
        if(n==-2) {
            Format *out=AMediaCodec_getOutputFormat(c);
            assert(out && !format);
            format=true;
            AMediaFormat_delete(out);
        } else if(n==0) {
            assert(format && AMediaCodec_dequeueOutputBuffer(c,&info,0)<0);
            if(info.flags&4) ended=true;
            else {
                size_t bytes;
                assert(AMediaCodec_getOutputBuffer(c,0,&bytes) && bytes==(size_t)info.size && bytes);
                assert(info.pts>=pts);
                pts=info.pts;
                ++frames;
            }
            assert(!AMediaCodec_releaseOutputBuffer(c,0,false));
            assert(AMediaCodec_releaseOutputBuffer(c,0,false)<0);
            if(limit && frames==limit)break;
        } else assert(n==-1);
    }
    assert(ended || (limit && frames==limit));
    assert(!AMediaCodec_flush(c));
    assert(!AMediaCodec_stop(c));
    assert(!AMediaCodec_delete(c));
    assert(!AMediaExtractor_delete(e));
    return frames;
}
static long memory(void) {
    FILE *fp=fopen("/proc/self/smaps_rollup","r");
    if(!fp)return -1;
    char line[160];
    long pss=-1;
    while(fgets(line,sizeof line,fp)) if(sscanf(line,"Pss: %ld",&pss)==1)break;
    fclose(fp);
    return pss;
}
int main(int argc,char **argv) {
    if(argc!=5)return 2;
    int64_t offset=atoll(argv[2]),len=atoll(argv[3]);
    int frames=atoi(argv[4]);
    assert(!AMediaCodec_createDecoderByType("application/x-unsupported"));
    for(int i=0;i<10;++i) assert(decode(argv[1],offset,len,0,2)==2);
    if(getenv("MEDIA_STRESS")) {
        for(int i=0;i<50;++i) {
            assert(decode(argv[1],offset,len,0,12)==12);
            assert(decode(argv[1],offset,len,1,12)==12);
            if((i+1)%10==0)printf("stops=%d released_pss_kib=%ld\n",i+1,memory());
        }
    }
    int video=decode(argv[1],offset,len,0,0);
    int audio=decode(argv[1],offset,len,1,0);
    printf("frames=%d expected=%d audio packets=%d\n",video,frames,audio);
    return video==frames && audio>0?0:1;
}
