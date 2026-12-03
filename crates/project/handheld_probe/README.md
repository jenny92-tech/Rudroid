# 掌机探针 · 模拟按键、截图录屏、性能诊断

Handheld Probe 的主入口是 `crates/project/handheld_probe/devtools`。旧脚本可继续从 `crates/project/handheld_lab/devtools` 调用。

The host streams a POSIX probe over the selected transport. Run `devtools probe` to list available providers on that device and session. Python 3 is required only on the host. The Linux helpers use evdev, uinput and framebuffer when available. Build them for the target with `sh helpers/build-input-helper.sh OUTPUT` and install them in a private executable directory. The SSH, Docker and local transports retain the existing Pack controller conventions.

For an already connected ADB handheld, supply its serial and the absolute directory containing the test helpers. Keep one such directory per active test. Start a persistent pad before launching an isolated game through its normal user display and audio session. Older SDL games enumerate controllers at startup. Button names south/east and their evdev codes describe positions. Titles and firmware may map those differently.

```sh
lab() { ./devtools --transport adb --endpoint "$SERIAL" --helper-dir "$DEVICE_TEST_DIR" "$@"; }
lab probe
lab input-start --mode gamepad
lab input down
lab input south
lab input-stop
lab touch 32000 18000 --hold-ms 100
lab capture screen.png
```

The framebuffer or desktop may show a different plane from a fullscreen game. Select an observed card with `--drm-device /dev/dri/card0` when testing direct scanout. Use `input-info` and bounded `input-watch NAME` to distinguish delivered events from game-visible actions. A virtual pad does not establish that a person pressed the physical controller.

Install Pack's existing `record_screen.sh` in the device helper directory for developer recording. The Je-录屏助手 app and its packaging stay in Launcher Pack. `record probe` reports backend details. `clip output.mp4 --seconds 8` uses the backend's 5 fps KMS capture and retrieves the video. If target H.264 assembly fails, the host encodes the captured JPEGs using ffmpeg with libx264. `--record-ffmpeg /usr/bin/ffmpeg` selects a target encoder/capture binary and `clip --rotate clock` corrects a measured portrait scanout. Independent `record start|status|stop` use a separate test recording directory.

Run `python3 -m unittest discover -s tests` on the host. On Linux, compile `tests/test_handheld_input.c` with `cc -std=c11 -Wall -Wextra -Werror` and run it to test the native touch and failure paths without accessing a device.

Derived from the Launcher Pack handheld-lab controller, agent and native providers, including its direct-touch changes. Copyright jenny92-tech and contributors. See [LICENSE](LICENSE) for CC BY-NC-SA 4.0. This independent developer project is outside the Unity runtime kit.

## Read-only diagnostics

`devtools --transport adb --endpoint "$SERIAL" diagnose --seconds 2 --output ./reports` returns a unique local directory with JSON and Markdown. `snapshot` prints the same counters. Add `--pid "$TEST_PID"` for the chosen process. Compare elapsed time, aggregate CPU utilization, per-policy clock and paired driver GPU readings. CPU utilization excludes idle and iowait. Process CPU is normalized to one online logical CPU. Missing counters carry a reason. Core availability is a PATH inventory and does not establish permission to dump a process.

With Rudroid's existing ARM64 build image, `bash crates/scripts/docker-rust.sh handheld-memory` builds the optional `target/release/examples/handheld-memory` provider in the fixed Docker target cache. Place it in the private helper directory and set `--helper-dir` to use the same MIT Rust meminfo reader as Unity and NX. On other compatible Linux targets, the POSIX probe can forward the kernel's labelled KiB counters without installing it. Unlike Unity's low-memory policy, the report shows missing MemAvailable as unavailable. The probe reads accounting files; RSS, PSS, dirty/private/anonymous/file and swap values come from kernel accounting.

The standalone helper build takes a native Rust compiler for the shared evdev reader,
or a matching static archive via `HANDHELD_EVDEV_LIB`. In this workspace run
`bash crates/scripts/docker-rust.sh evdev` for both ARM64 libraries under
`crates/target/docker-linux-arm64/target/evdev/`. Only install the linked helper.
