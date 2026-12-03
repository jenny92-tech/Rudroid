// Soul Knight exit handling sections and bounded save completion.
#include "../../host/hle.h"
#include "../title_hooks.h"
static pthread_mutex_t exit_lock=PTHREAD_MUTEX_INITIALIZER;
static unsigned soul_exit_depth;static int soul_exit_pending;static uint64_t soul_exit_deadline;
/* ISelfController exit locking gives the guest a cleanup interval after
 * notification 4. Match libnx appletLockExit's documented 15-second bound;
 * never let a normal SDL close interrupt a protected save immediately. */
HLE_FORCE("_ZN2nn2oe31EnterExitRequestHandlingSectionEv", "Defer normal host exit while the guest handles its exit request", void,soul_oe_enter_exit,void) {
    pthread_mutex_lock(&exit_lock);
    if(soul_exit_depth==UINT32_MAX)die("Linux exit handling nesting overflow");
    ++soul_exit_depth;pthread_mutex_unlock(&exit_lock);
}
HLE_FORCE("_ZN2nn2oe31LeaveExitRequestHandlingSectionEv", "Release a guest exit handling section after cleanup", void,soul_oe_leave_exit,void) {
    pthread_mutex_lock(&exit_lock);if(!soul_exit_depth)die("Linux unmatched exit handling leave");
    --soul_exit_depth;pthread_mutex_unlock(&exit_lock);
}
int soul_oe_request_exit(void) {
    pthread_mutex_lock(&exit_lock);
    if(!soul_exit_pending){soul_exit_pending=1;soul_exit_deadline=now_ns()+15000000000ull;dm_platform_notify(4);}
    int ready=!soul_exit_depth || now_ns()>=soul_exit_deadline;
    pthread_mutex_unlock(&exit_lock);return ready;
}
int soul_oe_exit_ready(void) {
    pthread_mutex_lock(&exit_lock);
    int ready=soul_exit_pending && (!soul_exit_depth || now_ns()>=soul_exit_deadline);
    pthread_mutex_unlock(&exit_lock);return ready;
}
HLE_FORCE("_ZN2nn2oe15ExitApplicationEv", "Guest completed cleanup and explicitly exits its host process", void,soul_oe_exit_application,void) {
    pthread_mutex_lock(&exit_lock);soul_exit_depth=0;pthread_mutex_unlock(&exit_lock);
    void dm_host_shutdown(const char *);dm_host_shutdown("nn::oe::ExitApplication");
}
