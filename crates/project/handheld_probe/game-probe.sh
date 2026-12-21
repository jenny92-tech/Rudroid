#!/bin/sh
# INPUT:  Linux device nodes, session providers and owner-selected helpers.
# OUTPUT: Game input, display facts, captured frames and recording status.
# POS:    Device functions shared by Rudroid and the Pack diagnostic front end.
if [ -n "${LAB_HELPERS:-}" ]; then
    PATH="$PATH:$LAB_HELPERS"
    export PATH
    HANDHELD_DEVTOOLS_STATE_DIR="$LAB_HELPERS/.handheld-lab"
    HANDHELD_LAB_RECORD_DIR="$HANDHELD_DEVTOOLS_STATE_DIR/recordings"
fi

has() {
    command -v "$1" >/dev/null 2>&1
}

section() {
    printf '\n===== %s =====\n' "$1"
}

capability() {
    # Stable TSV: capability, available, provider, detail.
    printf '%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "$4"
}

input_helper() {
    if has handheld-input && [ -w /dev/uinput ] && handheld-input probe >/dev/null 2>&1; then
        command -v handheld-input
        return 0
    fi
    return 1
}

input_provider() {
    if [ -n "${HANDHELD_DEVTOOLS_INPUT_HELPER:-}" ] && [ -x "$HANDHELD_DEVTOOLS_INPUT_HELPER" ]; then
        printf '%s\n' configured-helper
    elif input_helper >/dev/null 2>&1; then
        printf '%s\n' uinput-helper
    elif has xdotool && [ -n "${DISPLAY:-}" ]; then
        printf '%s\n' xdotool
    elif has wtype && [ -n "${WAYLAND_DISPLAY:-}" ]; then
        printf '%s\n' wtype
    else
        return 1
    fi
}

input_state_dir() {
    printf '%s\n' "${HANDHELD_DEVTOOLS_STATE_DIR:-/tmp/handheld-devtools}"
}

capture_provider() {
    if [ -n "${HANDHELD_DEVTOOLS_DRM_DEVICE:-}" ]; then
        [ -r "$HANDHELD_DEVTOOLS_DRM_DEVICE" ] && has ffmpeg || return 1
        printf '%s\n' ffmpeg-kms
    elif [ -n "${HANDHELD_DEVTOOLS_CAPTURE_HELPER:-}" ] && [ -x "$HANDHELD_DEVTOOLS_CAPTURE_HELPER" ]; then
        printf '%s\n' configured-helper
    elif has grim && [ -n "${WAYLAND_DISPLAY:-}" ]; then
        printf '%s\n' grim
    elif has import && [ -n "${DISPLAY:-}" ]; then
        printf '%s\n' imagemagick
    elif has fbgrab && [ -r /dev/fb0 ]; then
        printf '%s\n' fbgrab
    elif has handheld-fbshot && [ -r /dev/fb0 ]; then
        printf '%s\n' handheld-fbshot
    elif has ffmpeg && [ -d /dev/dri ]; then
        for lab_card in /dev/dri/card*; do
            if [ -r "$lab_card" ]; then
                printf '%s\n' ffmpeg-kms
                return 0
            fi
        done
        return 1
    else
        return 1
    fi
}

render_provider() {
    if has drm_info; then
        printf '%s\n' drm_info
    elif has modetest; then
        printf '%s\n' modetest
    elif [ -d /sys/class/drm ]; then
        printf '%s\n' drm-sysfs
    elif has xrandr && [ -n "${DISPLAY:-}" ]; then
        printf '%s\n' xrandr
    elif has fbset && [ -r /dev/fb0 ]; then
        printf '%s\n' fbset
    else
        return 1
    fi
}

show_file() {
    lab_path=$1
    lab_lines=$2
    if [ -r "$lab_path" ]; then
        printf '\n--- %s ---\n' "$lab_path"
        sed -n "1,${lab_lines}p" "$lab_path"
    fi
}

cmd_input_info() {
    show_file /proc/bus/input/devices 1600
    if [ -d /sys/class/input ]; then
        for lab_input in /sys/class/input/input*; do
            [ -d "$lab_input" ] || continue
            printf '\n--- %s ---\n' "$lab_input"
            show_file "$lab_input/name" 5
            show_file "$lab_input/id/bustype" 5
            show_file "$lab_input/id/vendor" 5
            show_file "$lab_input/id/product" 5
        done
    fi
}

cmd_input_watch() {
    has handheld-event || {
        printf 'event observation requires handheld-event helper\n' >&2
        return 69
    }
    lab_name=${1:-}
    [ -n "$lab_name" ] || { printf 'input name required\n' >&2; return 64; }
    handheld-event "$lab_name" "${2:-5000}" "${3:-4}"
}

cmd_render_info() {
    lab_provider=$(render_provider 2>/dev/null || true)
    case $lab_provider in
        drm_info)
            drm_info 2>&1 | sed -n '1,2400p'
            ;;
        modetest)
            modetest -p 2>&1 | sed -n '1,2400p'
            ;;
        drm-sysfs)
            for lab_entry in /sys/class/drm/*; do
                [ -e "$lab_entry" ] || continue
                printf '\n--- %s ---\n' "$lab_entry"
                for lab_fact in status enabled modes mode dpms; do
                    show_file "$lab_entry/$lab_fact" 120
                done
            done
            for lab_state in /sys/kernel/debug/dri/*/state; do
                [ -r "$lab_state" ] || continue
                show_file "$lab_state" 2400
            done
            ;;
        xrandr)
            xrandr --verbose 2>&1 | sed -n '1,2400p'
            ;;
        fbset)
            fbset -i 2>&1 | sed -n '1,400p'
            ;;
        *)
            printf 'render observation unsupported\n' >&2
            return 69
            ;;
    esac
}

normalized_button() {
    printf '%s' "$1" | tr '[:upper:]' '[:lower:]' | tr '-' '_'
}

xdotool_key() {
    case $1 in
        dpad_up|up) printf '%s\n' Up ;;
        dpad_down|down) printf '%s\n' Down ;;
        dpad_left|left) printf '%s\n' Left ;;
        dpad_right|right) printf '%s\n' Right ;;
        south|confirm) printf '%s\n' Return ;;
        east|cancel) printf '%s\n' Escape ;;
        start) printf '%s\n' Return ;;
        select) printf '%s\n' space ;;
        *) return 1 ;;
    esac
}

cmd_input() {
    lab_button=$(normalized_button "${1:-}")
    lab_hold=${2:-80}
    case $lab_hold in
        ''|*[!0-9]*) printf 'invalid hold time\n' >&2; return 64 ;;
    esac
    [ "$lab_hold" -le 10000 ] || { printf 'hold time exceeds 10000 ms\n' >&2; return 64; }
    lab_provider=$(input_provider 2>/dev/null || true)
    case $lab_provider in
        configured-helper)
            "$HANDHELD_DEVTOOLS_INPUT_HELPER" tap "$lab_button" "$lab_hold"
            ;;
        uinput-helper)
            lab_helper=$(input_helper)
            lab_state=$(input_state_dir)
            lab_fifo="$lab_state/input.fifo"
            lab_pid_file="$lab_state/input.pid"
            lab_pid=""
            [ -r "$lab_pid_file" ] && lab_pid=$(sed -n '1p' "$lab_pid_file")
            if [ -n "$lab_pid" ] && kill -0 "$lab_pid" 2>/dev/null && [ -p "$lab_fifo" ]; then
                printf '%s %s\n' "$lab_button" "$lab_hold" >"$lab_fifo"
            else
                "$lab_helper" tap "$lab_button" "$lab_hold" "${HANDHELD_DEVTOOLS_INPUT_MODE:-gamepad}"
            fi
            ;;
        xdotool)
            lab_key=$(xdotool_key "$lab_button") || {
                printf 'button not mapped by xdotool provider: %s\n' "$lab_button" >&2
                return 65
            }
            xdotool key --clearmodifiers "$lab_key"
            ;;
        wtype)
            lab_key=$(xdotool_key "$lab_button") || {
                printf 'button not mapped by wtype provider: %s\n' "$lab_button" >&2
                return 65
            }
            wtype -k "$lab_key"
            ;;
        *)
            printf 'input injection unsupported\n' >&2
            return 69
            ;;
    esac
}

cmd_input_start() {
    lab_provider=$(input_provider 2>/dev/null || true)
    [ "$lab_provider" = uinput-helper ] || {
        printf 'persistent input requires writable uinput and handheld-input helper\n' >&2
        return 69
    }
    lab_helper=$(input_helper 2>/dev/null || true)
    [ -n "$lab_helper" ] || {
        printf 'persistent input requires handheld-input helper\n' >&2
        return 69
    }
    lab_mode=${1:-${HANDHELD_DEVTOOLS_INPUT_MODE:-gamepad}}
    case $lab_mode in gamepad|keyboard) ;; *) printf 'invalid input mode\n' >&2; return 64 ;; esac
    lab_state=$(input_state_dir)
    lab_fifo="$lab_state/input.fifo"
    lab_pid_file="$lab_state/input.pid"
    lab_log="$lab_state/input.log"
    mkdir -p "$lab_state"
    lab_pid=""
    [ -r "$lab_pid_file" ] && lab_pid=$(sed -n '1p' "$lab_pid_file")
    if [ -n "$lab_pid" ] && kill -0 "$lab_pid" 2>/dev/null && [ -p "$lab_fifo" ]; then
        printf 'ready pid=%s mode=%s fifo=%s\n' "$lab_pid" "$lab_mode" "$lab_fifo"
        return 0
    fi
    rm -f "$lab_fifo" "$lab_pid_file"
    if has setsid; then
        nohup setsid "$lab_helper" serve "$lab_fifo" "$lab_mode" >"$lab_log" 2>&1 </dev/null &
    else
        nohup "$lab_helper" serve "$lab_fifo" "$lab_mode" >"$lab_log" 2>&1 </dev/null &
    fi
    lab_pid=$!
    printf '%s\n' "$lab_pid" >"$lab_pid_file"
    lab_attempt=0
    while [ "$lab_attempt" -lt 50 ]; do
        if [ -p "$lab_fifo" ] && kill -0 "$lab_pid" 2>/dev/null; then
            printf 'ready pid=%s mode=%s fifo=%s\n' "$lab_pid" "$lab_mode" "$lab_fifo"
            return 0
        fi
        sleep 0.1
        lab_attempt=$((lab_attempt + 1))
    done
    printf 'input helper did not become ready\n' >&2
    sed -n '1,80p' "$lab_log" >&2 2>/dev/null || true
    return 70
}

cmd_input_stop() {
    lab_state=$(input_state_dir)
    lab_fifo="$lab_state/input.fifo"
    lab_pid_file="$lab_state/input.pid"
    lab_pid=""
    [ -r "$lab_pid_file" ] && lab_pid=$(sed -n '1p' "$lab_pid_file")
    if [ -n "$lab_pid" ] && kill -0 "$lab_pid" 2>/dev/null; then
        if [ -p "$lab_fifo" ]; then printf 'QUIT\n' >"$lab_fifo"; fi
        lab_attempt=0
        while kill -0 "$lab_pid" 2>/dev/null && [ "$lab_attempt" -lt 30 ]; do
            sleep 0.1
            lab_attempt=$((lab_attempt + 1))
        done
        if kill -0 "$lab_pid" 2>/dev/null; then kill "$lab_pid" 2>/dev/null || true; fi
    fi
    rm -f "$lab_fifo" "$lab_pid_file"
    printf 'stopped\n'
}

cmd_capture() {
    lab_output=${1:-}
    [ -n "$lab_output" ] || {
        printf 'capture output path required\n' >&2
        return 64
    }
    lab_provider=$(capture_provider 2>/dev/null || true)
    case $lab_provider in
        configured-helper)
            "$HANDHELD_DEVTOOLS_CAPTURE_HELPER" "$lab_output"
            ;;
        grim)
            grim "$lab_output"
            ;;
        imagemagick)
            import -window root "$lab_output"
            ;;
        fbgrab)
            fbgrab "$lab_output"
            ;;
        handheld-fbshot)
            handheld-fbshot "$lab_output"
            ;;
        ffmpeg-kms)
            lab_card=${HANDHELD_DEVTOOLS_DRM_DEVICE:-}
            if [ -z "$lab_card" ]; then
                for lab_candidate in /dev/dri/card*; do
                    if [ -r "$lab_candidate" ]; then lab_card=$lab_candidate; break; fi
                done
            fi
            [ -n "$lab_card" ] || return 69
            ffmpeg -hide_banner -loglevel warning -y \
                -f kmsgrab -device "$lab_card" -i - \
                -vf "hwdownload,format=${HANDHELD_DEVTOOLS_DRM_FORMAT:-bgr0}" \
                -frames:v 1 "$lab_output"
            ;;
        *)
            printf 'capture unsupported\n' >&2
            return 69
            ;;
    esac
    [ -s "$lab_output" ] || {
        printf 'capture provider produced no image: %s\n' "$lab_output" >&2
        return 70
    }
    printf '%s\n' "$lab_output"
}

cmd_cleanup_temp() {
    lab_path=${1:-}
    case $lab_path in
        /tmp/handheld-devtools-*/*|'')
            printf 'invalid Handheld DevTools temporary path\n' >&2
            return 64
            ;;
        /tmp/handheld-devtools-*) ;;
        *)
            printf 'refusing to remove non-Handheld-DevTools path: %s\n' "$lab_path" >&2
            return 64
            ;;
    esac
    [ ! -d "$lab_path" ] || {
        printf 'refusing to remove directory: %s\n' "$lab_path" >&2
        return 64
    }
    rm -f "$lab_path"
}

game_capabilities() {
    if [ -r /proc/stat ]; then capability device-diagnostics yes linux "read-only IP, CPU, GPU and memory samples"; else capability device-diagnostics no none "Linux procfs unavailable"; fi
    if has handheld-event && [ -r /proc/bus/input/devices ]; then
        capability input-observe yes handheld-event "bounded evdev event observation"
    elif [ -r /proc/bus/input/devices ]; then
        capability input-observe yes procfs "inventory only"
    else
        capability input-observe no none "input inventory unavailable"
    fi

    lab_provider=$(input_provider 2>/dev/null || true)
    if [ -n "$lab_provider" ]; then
        capability input yes "$lab_provider" "system input injection"
    else
        capability input no none "no input provider"
    fi

    lab_provider=$(capture_provider 2>/dev/null || true)
    if [ -n "$lab_provider" ]; then
        capability capture yes "$lab_provider" "actual target output"
    else
        capability capture no none "no readable capture provider"
    fi

    lab_provider=$(render_provider 2>/dev/null || true)
    if [ -n "$lab_provider" ]; then
        capability render-observe yes "$lab_provider" "display and plane facts"
    else
        capability render-observe no none "no render provider"
    fi

    if input_helper >/dev/null 2>&1; then capability touch yes handheld-input "normalized direct single-touch"; else capability touch no none "handheld-input/uinput unavailable"; fi
    if has record_screen.sh; then capability record yes record_screen.sh "Pack recorder CLI; run record probe for KMS and encoder facts"; else capability record no none "Pack recorder CLI unavailable"; fi
}

game_touch() {
    lab_touch=$(input_helper) || { echo "touch requires handheld-input and writable uinput" >&2; return 69; }
    "$lab_touch" touch "$@"
}

game_record() {
    has record_screen.sh || { echo "Pack recorder CLI unavailable" >&2; return 69; }
    case ${1:-} in probe|start|status|stop) ;; *) return 64 ;; esac
    # Keep game tests in their own directory, separate from player recordings.
    REC_DIR=${HANDHELD_LAB_RECORD_DIR:-/tmp/handheld-lab-recordings} record_screen.sh "$1"
}

# The player recorder owns KMS, frame cadence and device-side assembly. Some
# firmware ffmpegs can grab frames but lack an H.264 encoder. Return the same
# JPEG sequence for host encoding in that case.
game_clip() (
    lab_output=${1:-}
    lab_seconds=${2:-}
    case $lab_seconds in ''|*[!0-9]*) return 64 ;; esac
    [ "$lab_seconds" -ge 1 ] && [ "$lab_seconds" -le 30 ] || return 64
    case $lab_output in /tmp/handheld-devtools-*/*) return 64 ;;
        /tmp/handheld-devtools-*.clip) ;; *) return 64 ;; esac
    has record_screen.sh || { echo 'Pack recorder CLI unavailable' >&2; return 69; }
    REC_DIR=$(mktemp -d /tmp/handheld-clip.XXXXXX) || return 1
    REC_FPS=5
    REC_KEEP_FRAMES=0
    if [ -n "${HANDHELD_DEVTOOLS_DRM_DEVICE:-}" ]; then
        REC_DRM_DEVICE=$HANDHELD_DEVTOOLS_DRM_DEVICE
        export REC_DRM_DEVICE
    fi
    export REC_DIR REC_FPS REC_KEEP_FRAMES
    trap 'if [ -f "$REC_DIR/.recorder.pid" ]; then record_screen.sh stop >&2 || :; fi; rm -rf "$REC_DIR"' EXIT
    trap 'exit 1' HUP INT TERM
    record_screen.sh start >&2 || return 1
    sleep "$lab_seconds"
    if record_screen.sh stop >&2; then
        set -- "$REC_DIR"/rec_*.mp4
        if [ "$#" -eq 1 ] && [ -s "$1" ]; then
            mv "$1" "$lab_output" && echo mp4
            return
        fi
    fi
    set -- "$REC_DIR"/rec_*/frame_*.jpg
    [ -s "$1" ] || { echo 'recorder produced no frames' >&2; return 70; }
    cat "$@" >"$lab_output" && echo mjpeg
)
