// Optional compatibility for older kits that have TypeRegistry.defineField
// but do not publish MediaCodecInfo constants. Capture a live JNIEnv at the
// existing Android surface hand-off, then forward the original call unchanged.
// Current android_base registers these fields itself and needs no bridge.
#define _GNU_SOURCE
#include "jni.h"
#include <dlfcn.h>
#include <limits.h>
#include <stdio.h>
#include <pthread.h>
#include <stdatomic.h>

typedef void *(*surface_fn)(JNIEnv *,jobject);
static _Atomic(surface_fn) platform;
static pthread_mutex_t lock=PTHREAD_MUTEX_INITIALIZER;
static int ready;

static int publish(JNIEnv *e) {
    jclass registry=(*e)->FindClass(e,"org/rudroid/runtime/TypeRegistry");
    if(!registry) return 0;
    jclass cls=(*e)->FindClass(e,"android/media/MediaCodecInfo$CodecCapabilities");
    if(!cls) return 0;
    jmethodID fn=(*e)->GetStaticMethodID(e,registry,"defineField",
        "(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/String;Z)V");
    if(!fn) return 0;
    jstring sig=(*e)->NewStringUTF(e,"I");
    if(!sig) return 0;
    static const struct {const char *name; int value;} colors[]={
        {"COLOR_FormatYUV420Planar",19},{"COLOR_FormatYUV420SemiPlanar",21},
        {"COLOR_FormatYUV420Flexible",0x7f420888},{"COLOR_FormatSurface",0x7f000789},
        {"COLOR_FormatYUV420PackedPlanar",20},{"COLOR_FormatYUV420PackedSemiPlanar",39},
    };
    for(size_t i=0;i<sizeof colors/sizeof colors[0];++i) {
        jstring k=(*e)->NewStringUTF(e,colors[i].name);
        if(!k) return 0;
        jvalue args[4]={{.l=cls},{.l=k},{.l=sig},{.z=1}};
        (*e)->CallStaticVoidMethodA(e,registry,fn,args);
        if((*e)->ExceptionCheck(e))return 0;
        jfieldID field=(*e)->GetStaticFieldID(e,cls,colors[i].name,"I");
        if(!field) return 0;
        (*e)->SetStaticIntField(e,cls,field,colors[i].value);
        if((*e)->ExceptionCheck(e))return 0;
    }
    return 1;
}
static void *on_surface(JNIEnv *e,jobject surface) {
    pthread_mutex_lock(&lock);
    if(!ready && e && !(*e)->ExceptionCheck(e)) {
        if((*e)->PushLocalFrame(e,16)==0) {
            ready=publish(e);
            (*e)->PopLocalFrame(e,NULL);
        }
        // Clear only a failure introduced by this optional bridge.
        if((*e)->ExceptionCheck(e)) (*e)->ExceptionClear(e);
        if(!ready) fprintf(stderr,"[media] codec field registration failed\n");
    }
    pthread_mutex_unlock(&lock);
    return atomic_load(&platform)(e,surface);
}

uintptr_t legacy_surface(const char *root, const char *loader) {
    if(!atomic_load(&platform)) {
        char path[PATH_MAX];
        if(snprintf(path,sizeof(path),"%s/%s.runtime/libplatform_sdl_runtime.so",root,loader)>=(int)sizeof(path))return 0;
        void *sdl=dlopen(path,RTLD_NOLOAD|RTLD_NOW);
        if(!sdl)return 0;
        uintptr_t (*get)(const char *,void *)=dlsym(sdl,"rudroid_sdl_guest_symbol");
        if(get)atomic_store(&platform,(surface_fn)get("ANativeWindow_fromSurface",NULL));
        dlclose(sdl); // kit pins SDL for the session
    }
    return atomic_load(&platform)?(uintptr_t)on_surface:0;
}
