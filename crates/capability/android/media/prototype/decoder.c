// Android NDK subset used by buffer-mode players. Each extractor owns a
// seekable, bounded input and one compressed packet. No URI/network decoding.
#define _POSIX_C_SOURCE 200809L
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/imgutils.h>
#include <libavutil/opt.h>
#include <fcntl.h>
#include <math.h>
#include <stdbool.h>
#include <unistd.h>
#include <sys/stat.h>
#include <inttypes.h>

enum { OK=0, UNSUPPORTED=-10002, INVALID=-10003, LIMIT=8*1024*1024 };
static int diagnostics;
__attribute__((constructor)) static void init(void) {
    const char *s=getenv("RUDROID_DIAGNOSTICS");
    diagnostics=s && !strcmp(s,"1");
#ifdef PRIVATE_FFMPEG
    // Only the embedded private copy is ours to configure. Custom AVIO has
    // no protocol and otherwise emits a warning on every extractor open.
    av_log_set_level(AV_LOG_ERROR);
#endif
}
#define TRACE(...) do { if(diagnostics) {fprintf(stderr,"[media] " __VA_ARGS__); } } while(0)
typedef struct {
    AVCodecParameters *params;
    AVDictionary *props;
    void *csd[2];
    size_t size[2];
    char *desc;
} Format;
Format *AMediaFormat_new(void) { return calloc(1,sizeof(Format)); }
int AMediaFormat_delete(Format *f) {
    if(!f) return INVALID;
    avcodec_parameters_free(&f->params);
    av_dict_free(&f->props);
    free(f->csd[0]);free(f->csd[1]);av_free(f->desc);free(f);return OK;
}
const char *AMediaFormat_toString(Format *f) {
    if(!f) return "";
    av_freep(&f->desc);
    return av_dict_get_string(f->props,&f->desc,'=',',')<0?"":f->desc;
}
void AMediaFormat_setString(Format *f,const char *k,const char *v) {
    if(f && k && v) av_dict_set(&f->props,k,v,0);
}
void AMediaFormat_setInt64(Format *f,const char *k,int64_t v) {
    if(f && k) av_dict_set_int(&f->props,k,v,0);
}
void AMediaFormat_setInt32(Format *f,const char *k,int32_t v) {AMediaFormat_setInt64(f,k,v);}
void AMediaFormat_setFloat(Format *f,const char *k,float v) {
    char text[48];snprintf(text,sizeof text,"%.9g",v);AMediaFormat_setString(f,k,text);
}
bool AMediaFormat_getString(Format *f,const char *k,const char **v) {
    AVDictionaryEntry *e=f && k?av_dict_get(f->props,k,NULL,AV_DICT_MATCH_CASE):NULL;
    if(!v || !e) return false;
    *v=e->value;return true;
}
bool AMediaFormat_getInt64(Format *f,const char *k,int64_t *v) {
    const char *s;char *end;
    if(!v || !AMediaFormat_getString(f,k,&s)) return false;
    errno=0;
    int64_t n=strtoll(s,&end,10);
    if(end==s || *end || errno==ERANGE) return false;
    *v=n;return true;
}
bool AMediaFormat_getInt32(Format *f,const char *k,int32_t *v) {
    int64_t n;
    if(!v || !AMediaFormat_getInt64(f,k,&n) || n<INT32_MIN || n>INT32_MAX) return false;
    *v=n;return true;
}
bool AMediaFormat_getFloat(Format *f,const char *k,float *v) {
    const char *s;char *end;
    if(!v || !AMediaFormat_getString(f,k,&s)) return false;
    float n=strtof(s,&end);
    if(end==s || *end || !isfinite(n)) return false;
    *v=n;return true;
}
static int slot(const char *k) {
    return k && !strcmp(k,"csd-0")?0:k && !strcmp(k,"csd-1")?1:-1;
}
bool AMediaFormat_getBuffer(Format *f,const char *k,void **buf,size_t *size) {
    int i=slot(k);
    if(!f || i<0 || !buf || !size || !f->csd[i]) return false;
    *buf=f->csd[i];*size=f->size[i];return true;
}
void AMediaFormat_setBuffer(Format *f,const char *k,const void *buf,size_t size) {
    int i=slot(k);
    if(!f || i<0 || !buf || !size || size>LIMIT) return;
    void *p=malloc(size);
    if(!p) return;
    memcpy(p,buf,size);free(f->csd[i]);f->csd[i]=p;f->size[i]=size;
}

typedef struct {
    void *user;
    ssize_t (*read)(void *,int64_t,void *,size_t);
    ssize_t (*size)(void *);
    void (*close)(void *);
} Source;
Source *AMediaDataSource_new(void) {return calloc(1,sizeof(Source));}
void AMediaDataSource_delete(Source *s) {free(s);}
void AMediaDataSource_setReadAt(Source *s,ssize_t (*fn)(void *,int64_t,void *,size_t)) {if(s)s->read=fn;}
void AMediaDataSource_setGetSize(Source *s,ssize_t (*fn)(void *)) {if(s)s->size=fn;}
void AMediaDataSource_setClose(Source *s,void (*fn)(void *)) {if(s)s->close=fn;}
void AMediaDataSource_setUserdata(Source *s,void *u) {if(s)s->user=u;}

typedef struct {
    Source source;
    int fd;
    int64_t base,len,pos;
    AVFormatContext *ctx;
    AVIOContext *io;
    AVPacket *sample;
    uint64_t selected;
    int last;
} Extractor;
Extractor *AMediaExtractor_new(void) {
    Extractor *e=calloc(1,sizeof *e);
    if(e) e->fd=-1;
    return e;
}
static void reset(Extractor *e) {
    av_packet_free(&e->sample);
    avformat_close_input(&e->ctx);
    if(e->io) av_freep(&e->io->buffer);
    avio_context_free(&e->io);
    if(e->fd>=0) close(e->fd);
    *e=(Extractor){.fd=-1};
}
int AMediaExtractor_delete(Extractor *e) {
    if(!e) return INVALID;
    void (*done)(void *)=e->source.close;
    void *user=e->source.user;
    reset(e);free(e);
    if(done) done(user);
    return OK;
}
static int read_part(void *ptr,uint8_t *buf,int n) {
    Extractor *e=ptr;
    if(e->pos>=e->len) return AVERROR_EOF;
    if(n>e->len-e->pos) n=e->len-e->pos;
    ssize_t got=e->source.read?e->source.read(e->source.user,e->pos,buf,n):
        pread(e->fd,buf,n,e->base+e->pos);
    if(got==0 || (e->source.read && got==-1)) return AVERROR_EOF;
    if(got<0 || got>n) return AVERROR(EIO);
    e->pos+=got;
    return got;
}
static int64_t seek_part(void *ptr,int64_t delta,int how) {
    Extractor *e=ptr;
    how &= ~AVSEEK_FORCE;
    if(how==AVSEEK_SIZE) return e->len;
    int64_t origin=how==SEEK_SET?0:how==SEEK_CUR?e->pos:how==SEEK_END?e->len:-1;
    if(origin<0 || delta < -origin || delta>e->len-origin) return AVERROR(EINVAL);
    return e->pos=origin+delta;
}
static int open_part(Extractor *e) {
    uint8_t *buf=av_malloc(32768);
    if(!buf) goto fail;
    e->io=avio_alloc_context(buf,32768,0,e,read_part,NULL,seek_part);
    if(!e->io){av_free(buf);goto fail;}
    e->sample=av_packet_alloc();e->ctx=avformat_alloc_context();
    if(!e->ctx || !e->sample) goto fail;
    e->ctx->pb=e->io;
    e->ctx->flags|=AVFMT_FLAG_CUSTOM_IO;
    e->ctx->max_streams=32;
    e->ctx->probesize=128*1024;
    e->ctx->max_analyze_duration=250000;
    e->ctx->protocol_whitelist=av_strdup("none");
    if(!e->ctx->protocol_whitelist ||
       avformat_open_input(&e->ctx,NULL,av_find_input_format("mov"),NULL)<0 ||
       !e->ctx->nb_streams || e->ctx->nb_streams>32) goto fail;
    TRACE("opened offset=%" PRId64 " bytes=%" PRId64 " tracks=%u\n",e->base,e->len,e->ctx->nb_streams);
    return OK;
fail:
    TRACE("open failed\n");reset(e);return UNSUPPORTED;
}
int AMediaExtractor_setDataSourceFd(Extractor *e,int fd,int64_t start,int64_t len) {
    struct stat st;
    TRACE("fd source offset=%" PRId64 " len=%" PRId64 "\n",start,len);
    if(!e || e->ctx || fd<0 || start<0 || len<=0 || fstat(fd,&st) || !S_ISREG(st.st_mode)
       || start>st.st_size || len>st.st_size-start) return UNSUPPORTED;
    e->fd=fcntl(fd,F_DUPFD_CLOEXEC,0);
    if(e->fd<0) return UNSUPPORTED;
    e->base=start;e->len=len;
    return open_part(e);
}
int AMediaExtractor_setDataSource(Extractor *e,const char *uri) {
    (void)e;(void)uri;TRACE("URI not supported\n");return UNSUPPORTED;
}
int AMediaExtractor_setDataSourceCustom(Extractor *e,Source *s) {
    TRACE("custom source\n");
    if(!e || e->ctx || !s || !s->read || !s->size) return UNSUPPORTED;
    ssize_t len=s->size(s->user);
    if(len<=0) return UNSUPPORTED;
    e->len=len;e->source=*s;
    return open_part(e);
}
size_t AMediaExtractor_getTrackCount(Extractor *e) {return e && e->ctx?e->ctx->nb_streams:0;}
static const char *mime(enum AVCodecID id) {
    return id==AV_CODEC_ID_H264?"video/avc":id==AV_CODEC_ID_AAC?"audio/mp4a-latm":NULL;
}
Format *AMediaExtractor_getTrackFormat(Extractor *e,size_t i) {
    if(i>=AMediaExtractor_getTrackCount(e)) return NULL;
    AVStream *s=e->ctx->streams[i];AVCodecParameters *p=s->codecpar;
    Format *f=AMediaFormat_new();
    if(!f) return NULL;
    f->params=avcodec_parameters_alloc();
    if(!f->params || avcodec_parameters_copy(f->params,p)<0) {AMediaFormat_delete(f);return NULL;}
    AMediaFormat_setString(f,"mime",mime(p->codec_id)?mime(p->codec_id):"application/octet-stream");
    AMediaFormat_setInt64(f,"durationUs",s->duration==AV_NOPTS_VALUE?e->ctx->duration:av_rescale_q(s->duration,s->time_base,AV_TIME_BASE_Q));
    if(p->codec_type==AVMEDIA_TYPE_VIDEO) {
        AMediaFormat_setInt32(f,"width",p->width);
        AMediaFormat_setInt32(f,"height",p->height);
        if(s->avg_frame_rate.den) AMediaFormat_setInt32(f,"frame-rate",(int)(av_q2d(s->avg_frame_rate)+0.5));
    } else {
        AMediaFormat_setInt32(f,"sample-rate",p->sample_rate);
        AMediaFormat_setInt32(f,"channel-count",p->ch_layout.nb_channels);
    }
    TRACE("track %zu %s\n",i,AMediaFormat_toString(f));
    return f;
}
int AMediaExtractor_selectTrack(Extractor *e,size_t i) {
    if(i>=AMediaExtractor_getTrackCount(e)) return INVALID;
    e->selected|=UINT64_C(1)<<i;return OK;
}
int AMediaExtractor_unselectTrack(Extractor *e,size_t i) {
    if(i>=AMediaExtractor_getTrackCount(e)) return INVALID;
    e->selected&=~(UINT64_C(1)<<i);
    if(e->sample->data && (size_t)e->sample->stream_index==i) av_packet_unref(e->sample);
    return OK;
}
static AVPacket *sample(Extractor *e) {
    if(!e || !e->ctx || !e->selected) return NULL;
    AVPacket *p=e->sample;
    if(p->data) return p;
    while(av_read_frame(e->ctx,p)>=0) {
        if(p->size>0 && p->size<=LIMIT && (unsigned)p->stream_index<32 &&
           (e->selected&(UINT64_C(1)<<p->stream_index))) return p;
        av_packet_unref(p);
    }
    return NULL;
}
ssize_t AMediaExtractor_readSampleData(Extractor *e,uint8_t *buf,size_t cap) {
    AVPacket *p=sample(e);
    if(!p || !buf || cap<(size_t)p->size) return -1;
    memcpy(buf,p->data,p->size);return p->size;
}
int AMediaExtractor_getSampleTrackIndex(Extractor *e) {AVPacket *p=sample(e);return p?p->stream_index:-1;}
uint32_t AMediaExtractor_getSampleFlags(Extractor *e) {AVPacket *p=sample(e);return p && (p->flags&AV_PKT_FLAG_KEY)?1:0;}
int64_t AMediaExtractor_getSampleTime(Extractor *e) {
    AVPacket *p=sample(e);
    if(!p) return -1;
    int64_t t=av_rescale_q(p->pts,e->ctx->streams[p->stream_index]->time_base,AV_TIME_BASE_Q);
    return t<0?0:t;
}
bool AMediaExtractor_advance(Extractor *e) {
    if(!sample(e)) return false;
    av_packet_unref(e->sample);
    return sample(e)!=NULL;
}
int AMediaExtractor_seekTo(Extractor *e,int64_t us,int mode) {
    if(!e || !e->ctx || mode<0 || mode>2) return INVALID;
    av_packet_unref(e->sample);
    return av_seek_frame(e->ctx,-1,us,mode==1?0:AVSEEK_FLAG_BACKWARD)<0?UNSUPPORTED:OK;
}

typedef struct {int32_t offset,size;int64_t pts;uint32_t flags;} Info;
typedef struct {
    AVCodecContext *ctx;
    AVFrame *frame;
    AVPacket *pending;
    uint8_t *input,*output;
    int capacity,bytes;
    enum AVCodecID id;
    bool started,input_busy,output_busy,changed,draining,eos,held;
    unsigned frames;
} Codec;
static const int video_buffer=2*1024*1024;
static const int audio_buffer=65536;
Codec *AMediaCodec_createDecoderByType(const char *type) {
    if(!type) return NULL;
    TRACE("decoder %s\n",type);
    enum AVCodecID id=!strcmp(type,"video/avc")?AV_CODEC_ID_H264:
        !strcmp(type,"audio/mp4a-latm")?AV_CODEC_ID_AAC:AV_CODEC_ID_NONE;
    if(!id || !avcodec_find_decoder(id)) return NULL;
    Codec *c=calloc(1,sizeof *c);
    if(c){c->id=id;c->capacity=id==AV_CODEC_ID_H264?video_buffer:audio_buffer;}
    return c;
}
Codec *AMediaCodec_createEncoderByType(const char *type) {(void)type;return NULL;}
Codec *AMediaCodec_createCodecByName(const char *name) {TRACE("named decoder %s\n",name?name:"");return NULL;}
static void clear_codec(Codec *c) {
    avcodec_free_context(&c->ctx);
    av_frame_free(&c->frame);av_packet_free(&c->pending);
    av_freep(&c->input);av_freep(&c->output);
    *c=(Codec){.id=c->id,.capacity=c->capacity};
}
int AMediaCodec_delete(Codec *c) {
    if(!c) return INVALID;
    TRACE("delete %s frames=%u\n",mime(c->id),c->frames);
    clear_codec(c);free(c);return OK;
}
int AMediaCodec_configure(Codec *c,Format *f,void *window,void *crypto,uint32_t flags) {
    TRACE("configure %s window=%d flags=%u\n",AMediaFormat_toString(f),!!window,flags);
    if(!c || !f || !f->params || c->ctx || window || crypto || flags || c->id!=f->params->codec_id) return UNSUPPORTED;
    AVCodecParameters *p=f->params;
    if(c->id==AV_CODEC_ID_H264 && (p->width<1 || p->height<1 || p->width>1920 || p->height>1088)) return UNSUPPORTED;
    if(c->id==AV_CODEC_ID_AAC && (p->ch_layout.nb_channels<1 || p->ch_layout.nb_channels>2))return UNSUPPORTED;
    const AVCodec *dec=avcodec_find_decoder(c->id);
    c->ctx=avcodec_alloc_context3(dec);
    c->frame=av_frame_alloc();c->pending=av_packet_alloc();
    c->input=av_malloc(c->capacity+AV_INPUT_BUFFER_PADDING_SIZE);
    if(!c->ctx || !c->input || !c->frame || !c->pending || avcodec_parameters_to_context(c->ctx,p)<0) goto fail;
    c->ctx->pkt_timebase=AV_TIME_BASE_Q;
    c->ctx->thread_count=1;
    c->ctx->max_pixels=2048*1152;
    if(avcodec_open2(c->ctx,dec,NULL)<0) goto fail;
    return OK;
fail:
    clear_codec(c);return UNSUPPORTED;
}
int AMediaCodec_setOutputSurface(Codec *c,void *surface) {(void)c;(void)surface;return UNSUPPORTED;}
int AMediaCodec_start(Codec *c) {
    if(!c || !c->ctx || c->started) return INVALID;
    c->started=true;return OK;
}
int AMediaCodec_stop(Codec *c) {
    if(!c) return INVALID;
    TRACE("stop %s frames=%u\n",mime(c->id),c->frames);
    clear_codec(c);return OK;
}
int AMediaCodec_flush(Codec *c) {
    if(!c || !c->started) return INVALID;
    avcodec_flush_buffers(c->ctx);av_packet_unref(c->pending);av_frame_unref(c->frame);
    c->draining=c->eos=c->held=c->input_busy=c->output_busy=false;return OK;
}
ssize_t AMediaCodec_dequeueInputBuffer(Codec *c,int64_t timeout) {
    (void)timeout;
    if(!c || !c->started) return INVALID;
    if(c->draining || c->input_busy || c->pending->size) return -1;
    c->input_busy=true;return 0;
}
uint8_t *AMediaCodec_getInputBuffer(Codec *c,size_t index,size_t *capacity) {
    if(!c || index || !c->input_busy || !capacity) return NULL;
    *capacity=c->capacity;return c->input;
}
static int submit(Codec *c) {
    int ret=avcodec_send_packet(c->ctx,c->pending->size?c->pending:NULL);
    if(ret==AVERROR(EAGAIN)) return OK;
    if(c->pending->size) av_packet_unref(c->pending);
    if(ret<0 && ret!=AVERROR_EOF){TRACE("send error=%d\n",ret);return UNSUPPORTED;}
    return OK;
}
int AMediaCodec_queueInputBuffer(Codec *c,size_t index,off_t offset,size_t size,uint64_t time,uint32_t flags) {
    if(!c || index || !c->input_busy || offset<0 || offset>c->capacity || size>(size_t)(c->capacity-offset))return INVALID;
    c->input_busy=false;
    if(flags&2) return OK; // codec parameters came from the extractor
    if(flags&4) c->draining=true;
    if(!size && !c->draining) return OK;
    if(size) {
        c->pending->data=c->input+offset;c->pending->size=size;
        c->pending->pts=(int64_t)time;
        memset(c->pending->data+size,0,AV_INPUT_BUFFER_PADDING_SIZE);
    }
    return submit(c);
}
Format *AMediaCodec_getOutputFormat(Codec *c) {
    if(!c || !c->ctx) return NULL;
    Format *f=AMediaFormat_new();
    if(!f)return NULL;
    AVCodecContext *p=c->ctx;
    if(c->id==AV_CODEC_ID_H264) {
        AMediaFormat_setString(f,"mime","video/raw");
        AMediaFormat_setInt32(f,"width",p->width);AMediaFormat_setInt32(f,"height",p->height);
        AMediaFormat_setInt32(f,"stride",(p->width+1)&~1);
        AMediaFormat_setInt32(f,"slice-height",(p->height+1)&~1);
        AMediaFormat_setInt32(f,"color-format",19); // COLOR_FormatYUV420Planar
        AMediaFormat_setInt32(f,"color-range",2);AMediaFormat_setInt32(f,"color-standard",1);
    } else {
        AMediaFormat_setString(f,"mime","audio/raw");
        AMediaFormat_setInt32(f,"channel-count",p->ch_layout.nb_channels);
        AMediaFormat_setInt32(f,"sample-rate",p->sample_rate);AMediaFormat_setInt32(f,"pcm-encoding",2);
    }
    if(!c->frames) TRACE("output %s\n",AMediaFormat_toString(f));
    return f;
}
static int convert(Codec *c) {
    AVFrame *f=c->frame;
    if(c->id==AV_CODEC_ID_H264) {
        int w=f->width,h=f->height;
        if(w<=0 || w>1920 || h<=0 || h>1088 || (f->format!=AV_PIX_FMT_YUV420P && f->format!=AV_PIX_FMT_YUVJ420P))return -1;
        int stride=(w+1)&~1,rows=(h+1)&~1,n=stride*rows*3/2;
        if(!c->output || c->bytes!=n) {
            av_freep(&c->output);c->output=av_mallocz(n);
            if(!c->output) return -1;
        }
        uint8_t *dst=c->output;
        for(int i=0;i<3;++i) {
            int pitch=i?stride/2:stride;
            for(int j=0;j<(i?(h+1)/2:h);++j)
                memcpy(dst+j*pitch,f->data[i]+(ptrdiff_t)j*f->linesize[i],i?(w+1)/2:w);
            dst+=pitch*(i?rows/2:rows);
        }
        return n;
    }
    int channels=f->ch_layout.nb_channels;
    if(f->format!=AV_SAMPLE_FMT_FLTP || channels<1 || channels>2 || f->nb_samples<1 || f->nb_samples>4096) return -1;
    if(!c->output) c->output=av_malloc(4096*2*sizeof(int16_t));
    if(!c->output)return -1;
    int16_t *out=(int16_t *)c->output;
    for(int i=0;i<f->nb_samples;++i) for(int ch=0;ch<channels;++ch) {
        float v=((float *)f->extended_data[ch])[i]*32768.f;
        *out++=!isfinite(v)?0:v>32767?32767:v< -32768?-32768:(int16_t)v;
    }
    return f->nb_samples*channels*2;
}
ssize_t AMediaCodec_dequeueOutputBuffer(Codec *c,Info *info,int64_t timeout) {
    (void)timeout;
    if(!c || !info || !c->started) return INVALID;
    if(c->output_busy || c->eos) return -1;
    if(!c->held) {
        if((c->pending->size || c->draining) && submit(c)!=OK) return UNSUPPORTED;
        int ret=avcodec_receive_frame(c->ctx,c->frame);
        if(ret==AVERROR(EAGAIN))return -1;
        if(ret==AVERROR_EOF) {
            *info=(Info){.flags=4};
            c->eos=c->output_busy=true;c->bytes=0;
            TRACE("eos %s frames=%u\n",mime(c->id),c->frames);return 0;
        }
        if(ret<0) return UNSUPPORTED;
        if(!c->changed) {c->changed=c->held=true;return -2;}
    }
    c->held=false;
    int n=convert(c);
    int64_t time=c->frame->pts;
    av_frame_unref(c->frame);
    if(n<0) return UNSUPPORTED;
    c->bytes=n;
    *info=(Info){.pts=time,.size=n};
    c->output_busy=true;
    if(!(c->frames++%300)) TRACE("%s frame=%u bytes=%d time=%" PRId64 "\n",mime(c->id),c->frames,n,time);
    return 0;
}
uint8_t *AMediaCodec_getOutputBuffer(Codec *c,size_t index,size_t *size) {
    if(!c || index || !c->output_busy || !size) return NULL;
    *size=c->bytes;
    return c->output;
}
int AMediaCodec_releaseOutputBuffer(Codec *c,size_t index,bool render) {
    (void)render;
    if(!c || index || !c->output_busy)return INVALID;
    c->output_busy=false;return OK;
}
int AMediaCodec_releaseOutputBufferAtTime(Codec *c,size_t index,int64_t at) {
    (void)at;return AMediaCodec_releaseOutputBuffer(c,index,true);
}

#define API(type,name,args,call,fail) type name args;
#include "api.h"
