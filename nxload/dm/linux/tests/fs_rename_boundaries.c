// INPUT: Synthetic writable/read-only HLE mounts on one host filesystem.
// OUTPUT: Rename stays inside one writable mount; failed moves preserve bytes.
// POS: Linux CPU fixture; no game resources, saves or device access.
#include "../../host/hle.h"
#include "../../android/services_fs.h"
#include <errno.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

struct dm_flags g_flag;
uint64_t g_t0_ns;
static unsigned checks;
#define CHECK(x) do { checks++; if (!(x)) { fprintf(stderr,"rename boundary failed line %d: %s\n",__LINE__,#x); exit(1); } } while (0)
uint64_t now_ns(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC,&t); return (uint64_t)t.tv_sec*1000000000+t.tv_nsec; }
void dm_prof_add(int id,uint64_t ns,uint64_t bytes) { (void)id;(void)ns;(void)bytes; }
void dm_guest_write_prepare(void *p,size_t n) { (void)p;(void)n; }
int dm_custom_lang_explicit(void) { return -1; }
size_t strlcpy(char *out,const char *in,size_t capacity) { size_t n=strlen(in);if(capacity){size_t copy=n<capacity-1?n:capacity-1;memcpy(out,in,copy);out[copy]=0;}return n; }

/* Override only for the old-source negative control, using the same fixture. */
#ifndef DM_TEST_HLE_FS_SOURCE
#define DM_TEST_HLE_FS_SOURCE "../../host/hle_fs.c"
#endif
#include DM_TEST_HLE_FS_SOURCE

static void payload(const char *path,const char *text) {
    FILE *file=fopen(path,"wb");CHECK(file);
    size_t size=strlen(text);CHECK(fwrite(text,1,size,file)==size);CHECK(!fclose(file));
}
static void retained(const char *path,const char *text) {
    char actual[64]={0};FILE *file=fopen(path,"rb");CHECK(file);
    size_t size=fread(actual,1,sizeof actual-1,file);CHECK(!ferror(file));CHECK(!fclose(file));
    CHECK(size==strlen(text)&&!strcmp(actual,text));
}
int main(void) {
    char root[]="/tmp/nx-fs-rename-XXXXXX";CHECK(mkdtemp(root));
    char work[1024],other[1024],rom[1024],source[1100],target[1100];
    snprintf(work,sizeof work,"%s/work",root);snprintf(other,sizeof other,"%s/other",root);snprintf(rom,sizeof rom,"%s/rom",root);
    CHECK(!mkdir(work,0700)&&!mkdir(other,0700)&&!mkdir(rom,0700));
    CHECK(!mount("work",work,0)&&!mount("worker",other,0)&&!mount("rom",rom,1));
    /* Different mount names remain different mounts even with one host root. */
    CHECK(!mount("alias",work,0));
    snprintf(source,sizeof source,"%s/source",work);payload(source,"original");
    snprintf(target,sizeof target,"%s/new",rom);
    CHECK(h_fs_RenameFile("work:/source","rom:/new")!=RES_OK);
    retained(source,"original");CHECK(access(target,F_OK)&&errno==ENOENT);
    snprintf(target,sizeof target,"%s/new",other);
    CHECK(h_fs_RenameFile("work:/source","worker:/new")!=RES_OK);
    retained(source,"original");CHECK(access(target,F_OK)&&errno==ENOENT);
    snprintf(target,sizeof target,"%s/new",work);
    CHECK(h_fs_RenameFile("work:/source","alias:/new")!=RES_OK);
    retained(source,"original");CHECK(access(target,F_OK)&&errno==ENOENT);
    snprintf(source,sizeof source,"%s/readonly",rom);payload(source,"read only");
    CHECK(h_fs_RenameFile("rom:/readonly","work:/new")!=RES_OK);
    retained(source,"read only");CHECK(access(target,F_OK)&&errno==ENOENT);
    /* A rejected move must not poison a subsequent ordinary in-mount move. */
    snprintf(source,sizeof source,"%s/source",work);
    CHECK(h_fs_RenameFile("work:/source","work:/new")==RES_OK);
    CHECK(access(source,F_OK)&&errno==ENOENT);retained(target,"original");
    CHECK(h_fs_RenameFile("work:/new","work:/new")==RES_PATH_EXISTS);
    retained(target,"original");CHECK(!dm_android_fs_remove_tree(root));
    printf("FS_RENAME_BOUNDARIES_OK checks=%u same_filesystem_readonly_and_cross_mount=1\n",checks);
}
