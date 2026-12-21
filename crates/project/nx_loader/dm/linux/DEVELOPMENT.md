# Runtime architecture and policy

## Data flow

Private Switch inputs are verified and prepared on the computer. The preparation pipeline rewrites the matching guest modules, builds classic resource/shader data and emits an identity-bound manifest. Installation selects explicit runtime, game, controller and player-profile paths; the Linux host loads the modules and adapts OS/NVN calls to SDL/Vulkan.

The shared host and graphics implementation remains in `dm/host` and `dm/gfx`. Linux services live here; input/filesystem helpers reused from `dm/android` stay behind their Linux platform guards.

## Ownership and safety

- Inputs are selected explicitly and remain separate from generated output.
- Stage reuse checks the input/output identities before accepting existing work.
- Archive names, bounds and overlap are checked before extraction.
- Existing player settings are seeded only on first installation; saves and identities remain in the selected profile.
- Receipt publication uses an exclusive temporary file and atomic replacement, rejecting symbolic links.
- Native resources remain owned until their actual GPU fence/CPU writeback boundary. Unknown layouts and unsupported mutations retain the conservative path.

## Build and release

Only production runtime targets define `DM_LINUX_PRODUCTION_BUILD`; they also require `NDEBUG`, a runtime kind and a source revision. The `.d2r_build` ELF section records these facts. `runtime_identity.py` checks the ELF structure, Release profile, kind, game tag and source match before packaging.

`build_revision.py` hashes maintained native sources and build policy. The resulting identity is a build fact, not a semantic format-version increment. Rebuild after native/source-policy changes; never edit an identity record to relabel an old binary.

## Logging and diagnostics

Default launches unset debug/service traces, frame capture and memory-report output. The formal launcher drains output through `log-errors.py`, retaining at most 64 KiB of matching error records. Normal transient guest work uses the OS temporary directory.

`D2R_DIAGNOSTICS=1` explicitly enables persistent per-session reports. Frame capture also needs `D2R_CAPTURE_FRAMES` set to a nonzero count. Keep captures and player data private; publish only a minimal sanitized error excerpt.

## Graphics scope

Runtime capability, game resource identity, actual driver extensions and display ownership all matter. Optional WSI is a process-local layer and does not replace the installed driver. Its Wayland surface wrapper also relies on a usable downstream interface; see [WSI.md](WSI.md).

Memory targets and rendering strategies are independent of complete-device acceptance. A smaller measured resident set, a limited scene or another board with the same SoC is not a general gameplay guarantee.


### D2R 94012 classic Vulkan texture baselines

The 94012 Vulkan renderer checks this policy once, at the first confirmed classic world frame. With `D2R_CLASSIC30=1`, the MiniLoong RK3566 RK817 LP4X device-tree model and 3584–4096 MiB of kernel-visible RAM qualify for an 8 MiB lifetime budget. The Linux guard must also have room above its reserve and optional-allocation headroom. Admitted CPU texture snapshots keep their original bytes and skip synchronous zlib packing. Replacements consume budget too. This reduces first-open stalls in the inventory and character panels.

`D2R_CLASSIC_RAW_BASELINES=0` selects the packed baseline policy. The existing explicit `=1` experiment bypasses the automatic board and headroom selection. `DM_TEXTURE_UPLOAD_PROFILE=1` reports the budget at world entry. GPU formats, dirty-block comparisons and the original title UI retain their existing paths.

### Smallest resident pool window

The Vulkan lookup walks live windows in insertion order. For a nonempty range it stops once the matching owner and render version supply a containing window of at most one allocation granule. Aligned starts and the clipped final granule guarantee minimality. Wider matches and empty reads retain the full smallest-window search. Each call still resolves the current owner and backing and observes the existing upload and fence rules. Set `DM_LINUX_POOL_WINDOW_FULL_SCAN=1` to compare with the exhaustive lookup.

On the 4 GiB MiniLoong, the menu budget shortened first-open display stalls in two paired trials. During 50 s and 25 s inventory holds it added about 0.24–0.25 ms of replay CPU per frame, with p99 around 66.6 ms in both modes. The pool lookup was measured independently and reduced stable inventory and character-panel replay CPU in both pairs.

### NX 真机场景批量巡检（离线分析工具）

在仓库根目录按需运行以下命令。采集在同一设备上逐项执行，排名和 A/B 差值在主机离线计算（设备侧只读采集建议优先复用 `crates/project/handheld_probe`）：

```sh
patrol=crates/project/nx_loader/dm/linux/performance_patrol.py
python3 "$patrol" collect private/routes.json --output .scratch/nx-patrol/evidence
python3 "$patrol" report private/observations.csv > .scratch/nx-patrol/report.json
```

路线文件是 JSON 数组，每项含 `name`、相对路线文件的可信 Python `adapter` 路径和字符串数组 `args`。适配器的首个参数是本次独立输出目录，后接 `args`，可调用 Pack 场景、`handheld_probe`、标题控制文件及已有日志转换器。它负责选取隔离档、验证到达条件、结束本次进程及记录原始证据；适配器失败会停止后续设备动作，正式入口无需加载采集器。

`report` 可读多个 CSV（`device`、`title_build`、`backend`、`elf`、`quality`、`player_settings`、`seed`、`diagnostics`、`route_revision`、`origin`、`scene`、`arm`、`pair`、`status`、`metric`、`unit`、`scope`、`value`、`source`）。仅将画面及对应时窗已复核的行标为 `verified`，缺测值留空；各组内先取同臂和配对编号的中位再给出 B−A。独占 CPU 分桶使用 `exclusive_cpu` 和 `ms/frame`。

可选 Weston timeline 可通过 `weston_scene_intervals.py TIMELINE --output DSI-1 --surface EXACT_DESCRIPTION --start-ns BEGIN --end-ns END` 复算显示间隔；`performance_patrol.py summarize CASE --surface EXACT_DESCRIPTION` 可将原始采样压成每场景 JSON 行；`mechanisms` 按相同配置、实验臂和场景集合列出各独占 CPU 阶段。
