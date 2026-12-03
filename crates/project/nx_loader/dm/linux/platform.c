// INPUT:  Explicit Linux launch settings and the shared HLE registration table.
// OUTPUT:  Platform-service values used during original static initialization.
// POS:    Replace Horizon's language query without using another game's offsets.
#include "../host/hle.h"
#include <errno.h>
#include <fcntl.h>
#include <stdatomic.h>
#include <pthread.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>
#include "title_hooks.h"

static pthread_once_t mode_once=PTHREAD_ONCE_INIT, identity_once=PTHREAD_ONCE_INIT;
static _Atomic int operation_mode, focus_state=1;
static pthread_mutex_t notification_lock=PTHREAD_MUTEX_INITIALIZER;
static unsigned operation_notifications, performance_notifications;
static uint32_t notifications[4];

static unsigned notification_count;
static uint8_t device_identity[16];

static void mode_init(void) {
    const char *value=getenv("DM_OPMODE");
    if(value && strcmp(value,"0") && strcmp(value,"1"))die("Linux DM_OPMODE must be 0 or 1");
    atomic_store(&operation_mode,value ? atoi(value) : 0);
}
int dm_opmode(void) { pthread_once(&mode_once,mode_init);return atomic_load(&operation_mode); }
static void notify_locked(uint32_t message) {
    for(unsigned i=0;i<notification_count;i++)if(notifications[i]==message)return;
    if(notification_count==4)die("Linux platform notification capacity");
    notifications[notification_count++]=message;
}
void dm_platform_notify(unsigned message) {
    pthread_mutex_lock(&notification_lock);
    notify_locked(message);
    pthread_mutex_unlock(&notification_lock);
}

void dm_focus_set(int state) {
    if(state<1||state>3)die("Linux invalid focus state %d",state);
    if(atomic_exchange(&focus_state,state)==state)return;
    LOG("LINUX_FOCUS_STATE state=%d",state);
#ifdef DM_LINUX_GFX
    dm_audio_suspend(state!=1);
#endif
    pthread_mutex_lock(&notification_lock);notify_locked(15);pthread_mutex_unlock(&notification_lock);
}
void dm_set_opmode(int mode) {
    if(mode!=0&&mode!=1)die("Linux invalid operation mode %d",mode);
    (void)dm_opmode();
    if(atomic_exchange(&operation_mode,mode)==mode)return;
    pthread_mutex_lock(&notification_lock);
    if(operation_notifications)notify_locked(30);
    if(performance_notifications)notify_locked(31);
    pthread_mutex_unlock(&notification_lock);
}
static void identity_io(int fd,void *bytes,size_t size,int writing) {
    size_t done=0;
    while(done<size) {
        ssize_t n=writing ? write(fd,(uint8_t *)bytes+done,size-done) : read(fd,(uint8_t *)bytes+done,size-done);
        if(n<0&&errno==EINTR)continue;
        if(n<=0)die("Linux private device identity %s failed errno=%d",writing?"write":"read",errno);
        done+=(size_t)n;
    }
}
static void identity_init(void) {
    const char *path=getenv("DM_PROFILE_DIR");
    if(!path||path[0]!='/')die("Set DM_PROFILE_DIR to an owned absolute profile directory");
    int directory=open(path,O_RDONLY|O_DIRECTORY|O_CLOEXEC|O_NOFOLLOW);
    if(directory<0)die("Linux private profile directory open failed errno=%d",errno);
    int fd=openat(directory,"device-id.bin",O_RDONLY|O_CLOEXEC|O_NOFOLLOW|O_NONBLOCK);
    if(fd<0&&errno==ENOENT) {
        arc4random_buf(device_identity,sizeof device_identity);
        device_identity[6]=(device_identity[6]&15u)|64u;
        device_identity[8]=(device_identity[8]&63u)|128u;
        char temporary[64];
        snprintf(temporary,sizeof temporary,"device-id.%d.%08x.new",getpid(),arc4random());
        int output=openat(directory,temporary,O_WRONLY|O_CREAT|O_EXCL|O_CLOEXEC|O_NOFOLLOW,0600);
        if(output<0)die("Linux private identity create failed errno=%d",errno);
        identity_io(output,device_identity,sizeof device_identity,1);
        int flushed=fsync(output), flush_error=errno;
        int closed=close(output);
        if(flushed||closed)die("Linux private identity flush failed errno=%d",flushed?flush_error:errno);
        if(syscall(SYS_renameat2,directory,temporary,directory,"device-id.bin",1u)) {
            int error=errno;
            unlinkat(directory,temporary,0);
            if(error!=EEXIST)die("Linux private identity publish failed errno=%d",error);
        }
        if(fsync(directory))die("Linux private profile sync failed errno=%d",errno);
        fd=openat(directory,"device-id.bin",O_RDONLY|O_CLOEXEC|O_NOFOLLOW|O_NONBLOCK);
    }
    if(fd<0)die("Linux private identity open failed errno=%d",errno);
    struct stat status;
    if(fstat(fd,&status)||!S_ISREG(status.st_mode)||status.st_size!=sizeof device_identity)
        die("Linux private identity must be a 16-byte regular file");
    identity_io(fd,device_identity,sizeof device_identity,0);
    close(fd);close(directory);
    if((device_identity[6]&240u)!=64u||(device_identity[8]&192u)!=128u)
        die("Linux private identity is not a valid local UUID");
}

HLE_FORCE("_ZN2nn2oe18GetDesiredLanguageEv", "Linux language configuration replaces unavailable Horizon oe service", uint64_t, linux_language, void) {
    const char *language = getenv("DM_LANG");
    char code[8] = {0};
    strlcpy(code, language ? language : "zh-Hans", sizeof code);
    uint64_t result;
    memcpy(&result, code, sizeof result);
    return result;
}

HLE_FORCE("_ZN2nn2oe27SetPerformanceConfigurationENS0_15PerformanceModeEi",
    "Guest Tegra frequency hints are diagnostic only; native Linux governors retain clock ownership", void,
    linux_performance_configuration, int mode, unsigned configuration) {
    if(mode!=0&&mode!=1)die("Linux invalid performance hint mode %d",mode);
    LOG("LINUX_APM unsupported Tegra request mode=%d configuration=%#x; native Linux governors retained", mode, configuration);
}

HLE_FORCE("_ZN2nn2oe16GetOperationModeEv", "Selected Linux guest execution profile", int, linux_operation_mode, void) {return dm_opmode();}
HLE_FORCE("_ZN2nn2oe18GetPerformanceModeEv", "Guest profile query, independent of physical Linux clock rates", int, linux_performance_mode, void) {return dm_opmode();}
HLE_FORCE("_ZN2nn2oe20GetCurrentFocusStateEv", "Actual SDL foreground state", int, linux_focus, void) {return atomic_load(&focus_state);}
HLE_FORCE("_ZN2nn2oe25TryPopNotificationMessageEPj", "SDL/configuration state invalidation notifications", unsigned, linux_notification, uint32_t *out) {
    dm_title_notification_poll(__builtin_return_address(0));
    if(!out)die("Linux notification output is null");
    pthread_mutex_lock(&notification_lock);
    unsigned present=notification_count!=0;
    if(present){*out=notifications[0];--notification_count;memmove(notifications,notifications+1,notification_count*sizeof *notifications);}
    pthread_mutex_unlock(&notification_lock);return present;
}
HLE_FORCE("_ZN2nn2oe42SetOperationModeChangedNotificationEnabledEb", "Enable notifications for real guest-profile changes", void, linux_operation_notifications, unsigned enabled) {
    pthread_mutex_lock(&notification_lock);operation_notifications=(enabled&255u)!=0;pthread_mutex_unlock(&notification_lock);
}
HLE_FORCE("_ZN2nn2oe44SetPerformanceModeChangedNotificationEnabledEb", "Enable notifications for real guest-profile changes", void, linux_performance_notifications, unsigned enabled) {
    pthread_mutex_lock(&notification_lock);performance_notifications=(enabled&255u)!=0;pthread_mutex_unlock(&notification_lock);
}
HLE_FORCE("_ZN2nn2oe28SetResumeNotificationEnabledEb", "SDL focus notifications carry the actual resume/foreground state", void, linux_resume_notifications, unsigned enabled) {
    LOG("LINUX_OE resume notifications=%u; SDL foreground changes use focus invalidations",(enabled&255u)!=0);
}
HLE_FORCE("_ZN2nn2oe20SetFocusHandlingModeENS0_17FocusHandlingModeE", "SDL reports focus without suspending guest workers", void, linux_focus_handling, int mode) {
    if(mode!=1)die("Linux focus handling mode %d requires a suspend/resume implementation",mode);
}
HLE_FORCE("_ZN2nn2oe17GetPseudoDeviceIdEPNS_4util4UuidE", "Persistent anonymous identity scoped to the selected local profile", void, linux_device_id, uint8_t *out) {
    if(!out)die("Linux device identity output is null");
    pthread_once(&identity_once,identity_init);memcpy(out,device_identity,sizeof device_identity);
}
HLE_FORCE("_ZN2nn2oe15EnableRecordingEv", "No Horizon recording UI; policy request logged", void, linux_enable_recording, void) {LOG("LINUX_OE recording policy enabled; no Horizon recorder");}
HLE_FORCE("_ZN2nn2oe16DisableRecordingEv", "No Horizon recording UI; policy request logged", void, linux_disable_recording, void) {LOG("LINUX_OE recording policy disabled");}
HLE_FORCE("_ZN2nn2oe16EnableScreenShotEv", "No Horizon screenshot UI; explicit host diagnostics remain separate", void, linux_enable_screenshot, void) {LOG("LINUX_OE screenshot policy enabled; no Horizon gallery");}
HLE_FORCE("_ZN2nn2oe17DisableScreenShotEv", "No Horizon screenshot UI; explicit host diagnostics remain separate", void, linux_disable_screenshot, void) {LOG("LINUX_OE screenshot policy disabled");}

HLE_FORCE("_ZN2nn3nsd9ResolveExEPNS0_4FqdnERKS1_", "Offline host does not resolve Nintendo service domains", Result,
    linux_service_domain, void *out, const void *input) {
    (void)out;(void)input;return RES_FAIL;
}

#ifdef DM_LINUX_GFX
/* Optional title-specific dynamic resolution is disabled for unreviewed 90447. */
void dm_android_scale3d_present(uint64_t presented_ns, uint64_t target_ns) { (void)presented_ns; (void)target_ns; }
void dm_3d_scale_resumed(void) {}
#endif
