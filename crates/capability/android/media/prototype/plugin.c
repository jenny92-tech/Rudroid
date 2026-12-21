// Linux process-local bootstrap for a Rudroid kit's public ELF source API.
// Only an explicitly opted-in loader gets this, never child programs.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <limits.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
typedef uintptr_t (*lookup_fn)(const char *,void *);
typedef int (*register_fn)(const char *,lookup_fn,void *);
static char backend[PATH_MAX];
static int debug;
static const char *loader;
static uintptr_t lookup(const char *name) {
    if(!name || (strncmp(name,"AMedia",6) && strncmp(name,"AMEDIAFORMAT_KEY_",17))) return 0;
    // Pin only once a media symbol is requested. The loader serializes dlopen,
    // but source lookups can be concurrent.
    static void *handle;
    static int tried;
    static pthread_mutex_t lock=PTHREAD_MUTEX_INITIALIZER;
    pthread_mutex_lock(&lock);
    if(!tried) {
        tried=1;
        handle=dlopen(backend,RTLD_LOCAL|RTLD_NOW);
        if(!handle && debug) fprintf(stderr,"[media] unavailable: %s\n",dlerror());
    }
    pthread_mutex_unlock(&lock);
    void *entry=handle?dlsym(handle,name):NULL;
    if(debug && !entry) fprintf(stderr,"[media] missing %s\n",name);
    return (uintptr_t)entry;
}
#ifdef LEGACY_CODEC_FIELDS
extern uintptr_t legacy_surface(const char *root, const char *loader);
#endif
static uintptr_t resolve(const char *name,void *user) {
    if(!name) return 0;
#ifdef LEGACY_CODEC_FIELDS
    if(!strcmp(name,"ANativeWindow_fromSurface")) return legacy_surface(user,loader);
#else
    (void)user;
#endif
    return !strcmp(name,"rudroid_media_lookup")?(uintptr_t)lookup:0;
}
__attribute__((constructor)) static void install(void) {
    static char root[PATH_MAX];
    char path[PATH_MAX];
    ssize_t n=readlink("/proc/self/exe",root,sizeof(root)-1);
    if(n<=0 || n>=(ssize_t)sizeof(root)-1) return;
    root[n]=0;
    char *slash=strrchr(root,'/');
    if(!slash) return;
    loader=slash+1;
    if(strcmp(loader,"jeloader")) return;
    *slash=0;
    debug=getenv("RUDROID_DIAGNOSTICS") && !strcmp(getenv("RUDROID_DIAGNOSTICS"),"1");
    if(snprintf(path,sizeof(path),"%s/%s.runtime/libandroid_elf_load.so",root,loader)>=(int)sizeof(path) ||
       snprintf(backend,sizeof(backend),"%s/media/decoder.so",root)>=(int)sizeof(backend)) return;
    void *elf=dlopen(path,RTLD_NOW|RTLD_LOCAL);
    register_fn add=elf?(register_fn)dlsym(elf,"rudroid_elf_symbol_source_register"):NULL;
    int id=add?add("ndk-playback",resolve,root):-1;
    void *(*load)(const char *)=elf?dlsym(elf,"rudroid_elf_exec_load"):NULL;
    if(id<0 || !load || snprintf(path,sizeof(path),"%s/media/libmediandk.so",root)>=(int)sizeof(path)) return;
    void *guest=load(path);
    if(debug) fprintf(stderr,"[media] registered source %d guest=%p\n",id,guest);

}
