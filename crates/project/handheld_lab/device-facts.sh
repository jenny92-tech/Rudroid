# INPUT:  A bounded sample interval, optional PID, Linux procfs/sysfs and ip.
# OUTPUT: Named counters and their sources for host-side report formatting.
# POS:    Read-only collection. Process files are filtered to accounting fields.

fact_section() { printf '\n@@\t%s\t%s\n' "$1" "$2"; }
fact_read() {
    fact_section "$1" "$2"
    if [ -r "$2" ]; then cat "$2" || echo '!! read failed'
    elif [ -e "$2" ]; then echo '!! permission denied'
    else echo '!! not exposed'; fi
}
fact_keys() {
    fact_section "$1" "$2"
    if [ -r "$2" ]; then awk -v pattern="$3" '$1 ~ pattern {print $1,$2,$3}' "$2" || echo '!! read failed'
    elif [ -e "$2" ]; then echo '!! permission denied'
    else echo '!! not exposed'; fi
}
fact_command() {
    fact_section "$1" "$2"; shift 2
    if command -v "$1" >/dev/null 2>&1; then "$@" || echo '!! command failed'
    else echo '!! tool unavailable'; fi
}
fact_pid() {
    fact_section "$1.pid" "/proc/$2/stat"
    if [ ! -r "/proc/$2/stat" ]; then echo '!! process exited or permission denied'; return; fi
    # After the final comm delimiter, fields 10,12,14,15,22 are at 8,10,12,13,20.
    awk '{sub(/^.*\) /,""); if (NF>=20) print $20,$8,$10,$12,$13}' "/proc/$2/stat" || echo '!! read failed'
}
sample_counters() {
    fact_read "$1.uptime" /proc/uptime
    fact_keys "$1.cpu_fields" /proc/stat '^cpu[0-9]*$'
    fact_section "$1.cpu" /proc/stat
    awk '$1=="cpu" {print;exit}' /proc/stat || echo '!! CPU counters unavailable'
    if [ -n "$2" ]; then fact_pid "$1" "$2"; fi
    for policy in /sys/devices/system/cpu/cpufreq/policy*; do
        [ -d "$policy" ] || continue
        fact_read "$1.freq.${policy##*/}.kHz" "$policy/scaling_cur_freq"
        fact_read "$1.freq.${policy##*/}.cpus" "$policy/related_cpus"
    done
    for gpu in /sys/class/devfreq/*; do
        [ -d "$gpu" ] || continue
        driver=$(readlink "$gpu/device/driver" 2>/dev/null || :)
        case "${gpu##*/} ${driver##*/}" in *gpu*|*mali*|*adreno*|*panfrost*) ;; *) continue ;; esac
        gpu_id=${gpu##*/}
        fact_read "$1.gpu.$gpu_id.freq" "$gpu/cur_freq"
        fact_read "$1.gpu.$gpu_id.load" "$gpu/load"
        fact_read "$1.gpu.$gpu_id.util" "$gpu/device/utilisation"
        if [ "$1" = begin ]; then
            fact_read "gpu.$gpu_id.model" "$gpu/device/gpuinfo"
            fact_section "gpu.$gpu_id.driver" "$gpu/device/driver"
            printf '%s\n' "${driver##*/}"
        fi
    done
    for card in /sys/class/drm/card[0-9]*; do
        case ${card##*/} in *-*) continue ;; esac
        [ -d "$card/device" ] || continue
        id=${card##*/}
        if [ "$1" = begin ]; then
            fact_section "drm.$id.driver" "$card/device/driver"
            drv=$(readlink "$card/device/driver") && printf '%s\n' "${drv##*/}" || echo '!! driver unavailable'
        fi
        [ ! -e "$card/device/gpu_busy_percent" ] || fact_read "$1.gpu.$id.util" "$card/device/gpu_busy_percent"
        [ ! -e "$card/gt_cur_freq_mhz" ] || fact_read "$1.gpu.$id.mhz" "$card/gt_cur_freq_mhz"
    done
}
device_facts() (
    interval=${1:-1}
    pid=${2:-}
    case $interval in 1|2|3|4|5|6|7|8|9|10) ;; *) return 64 ;; esac
    case $pid in '' ) ;; 0|*[!0-9]*) return 64 ;; esac
    fact_command time.start 'date -u' date -u '+%Y-%m-%dT%H:%M:%SZ'
    sample_counters begin "$pid"
    sleep "$interval"
    sample_counters end "$pid"
    fact_command time.end 'date -u' date -u '+%Y-%m-%dT%H:%M:%SZ'
    fact_read cpu.present /sys/devices/system/cpu/present
    fact_read cpu.online /sys/devices/system/cpu/online
    fact_section os /etc/os-release
    awk '/^(ID|PRETTY_NAME|VERSION_ID)=/ {print}' /etc/os-release || echo '!! OS release unavailable'
    fact_command kernel uname uname -srmo
    fact_command ip.link 'ip -o link show' ip -o link show
    fact_command ip.address 'ip -o address show' ip -o address show
    fact_command ip.route4 'ip -4 route show default' ip -4 route show default
    fact_command ip.route6 'ip -6 route show default' ip -6 route show default
    if ! ip -o address show >/dev/null 2>&1; then
        fact_command ifconfig 'ifconfig -a' ifconfig -a
    fi
    if ! ip -4 route show default >/dev/null 2>&1; then fact_read route4.proc /proc/net/route; fi
    if ! ip -6 route show default >/dev/null 2>&1; then fact_read route6.proc /proc/net/ipv6_route; fi
    if has handheld-memory; then
        fact_section memory '/proc/meminfo via rudroid-linux-proc-memory'
        handheld-memory || echo '!! native meminfo reader failed'
    else
        fact_keys memory /proc/meminfo '^(MemTotal|MemAvailable|MemFree|SwapTotal|SwapFree):$'
    fi
    if [ -n "$pid" ]; then
        fact_keys pid.status "/proc/$pid/status" '^(VmRSS|RssAnon|RssFile|RssShmem|VmSwap):$'
        pattern='^(Rss|Pss|Pss_Anon|Pss_File|Pss_Shmem|Private_Clean|Private_Dirty|Private_Hugetlb|Anonymous|Swap|SwapPss):$'
        if [ ! -e "/proc/$pid/smaps_rollup" ] && [ -r "/proc/$pid/smaps" ]; then
            fact_section pid.rollup "/proc/$pid/smaps (summed accounting fields)"
            awk -v pattern="$pattern" '$1 ~ pattern && $3=="kB" {a[$1]+=$2} END {for(k in a) printf "%s %.0f kB\n",k,a[k]}' "/proc/$pid/smaps" || echo '!! read failed'
        else
            fact_keys pid.rollup "/proc/$pid/smaps_rollup" "$pattern"
        fi
        fact_pid final "$pid"
    fi
    fact_section core PATH
    for tool in gcore gdb; do command -v "$tool" || :; done
)
