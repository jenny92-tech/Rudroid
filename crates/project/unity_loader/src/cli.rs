//! INPUT:  CLI arguments, a native kit and Host Config
//! OUTPUT:  native lifecycle diagnostics and ExitCode
//! POS:    shared CLI body for jeloader
//! jeloader CLI.
//!
//! Install the Host Config for every plugin getter, bring up the capability
//! kit through the three phases, map the guest SOs from `[paths].game_files`
//! and run the engine profile lifecycle (prepare → bootstrap → run). Any
//! missing key/directory/SO, missing required guest function, wrong JNI return
//! or failed phase exits non-zero naming the reason.
#![deny(unsafe_op_in_unsafe_fn)]

use std::path::PathBuf;
use std::process::ExitCode;

use rudroid_host_config::HostConfig;
use rudroid_unity_loader::{
    bring_up, guest, host_api, load_deploy_dir, runtime, GuestPlan, Selection,
};

const USAGE: &str =
    "usage: jeloader <config.toml>\n       jeloader <deploy_dir> [--graphics-features | --probe-vulkan | --check-shader-cache | --precompile-shaders | --config <host-config.toml>] [--corpus <corpus.rshc>]";

struct Args {
    deploy_dir: PathBuf,
    config_path: Option<PathBuf>,
    corpus_path: Option<PathBuf>,
    graphics_features: bool,
    probe_vulkan: bool,
    check_shader_cache: bool,
    precompile_shaders: bool,
}

fn parse_args() -> Option<Args> {
    // Both installed and development binaries have the same name. A directory
    // is an explicit kit, while a single config file uses the kit beside the executable.
    let executable = std::env::current_exe().ok()?;
    let runtime_dir = executable.parent()?.join("jeloader.runtime");
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if let [arg] = raw.as_slice() {
        let graphics_features = arg == "--graphics-features";
        let probe_vulkan = arg == "--probe-vulkan";
        let deploy_dir = runtime_dir.clone();
        let config = !arg.starts_with('-') && !PathBuf::from(arg).is_dir()
            && (arg.ends_with(".toml") || PathBuf::from(arg).is_file());
        if config || ((graphics_features || probe_vulkan) && deploy_dir.is_dir()) {
            return Some(Args {
                deploy_dir,
                config_path: config.then(|| PathBuf::from(arg)),
                corpus_path: None,
                graphics_features,
                probe_vulkan,
                check_shader_cache: false,
                precompile_shaders: false,
            });
        }
    }
    let mut deploy_dir: Option<PathBuf> = None;
    let mut config_path: Option<PathBuf> = None;
    let mut corpus_path: Option<PathBuf> = None;
    let mut graphics_features = false;
    let mut probe_vulkan = false;
    let mut check_shader_cache = false;
    let mut precompile_shaders = false;
    let mut args = raw.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => match args.next() {
                Some(path) => config_path = Some(PathBuf::from(path)),
                None => return None,
            },
            "--corpus" => match args.next() {
                Some(path) => corpus_path = Some(PathBuf::from(path)),
                None => return None,
            },
            "--graphics-features" => graphics_features = true,
            "--probe-vulkan" => probe_vulkan = true,
            "--check-shader-cache" => check_shader_cache = true,
            "--precompile-shaders" => precompile_shaders = true,
            other if other.starts_with('-') => return None,
            other if deploy_dir.is_none() => deploy_dir = Some(PathBuf::from(other)),
            _ => return None,
        }
    }
    let deploy_dir = match deploy_dir {
        Some(dir) => dir,
        None if check_shader_cache || precompile_shaders => {
            let beside = runtime_dir.clone();
            if beside.is_dir() {
                beside
            } else {
                return None;
            }
        }
        None => return None,
    };
    Some(Args {
        deploy_dir,
        config_path,
        corpus_path,
        graphics_features,
        probe_vulkan,
        check_shader_cache,
        precompile_shaders,
    })
}

fn load_config(config_path: Option<&PathBuf>) -> Result<Option<HostConfig>, ExitCode> {
    match config_path {
        Some(path) => HostConfig::from_path(path).map(Some).map_err(|err| {
            rudroid_common::error!("jeloader: {err}");
            ExitCode::FAILURE
        }),
        None => Ok(None),
    }
}

pub fn run_cli() -> ExitCode {
    let Some(mut args) = parse_args() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let mode_count = usize::from(args.graphics_features)
        + usize::from(args.probe_vulkan)
        + usize::from(args.check_shader_cache)
        + usize::from(args.precompile_shaders);
    if mode_count > 1 {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    if args.graphics_features || args.probe_vulkan {
        if args.config_path.is_some() || args.corpus_path.is_some() {
            eprintln!("{USAGE}"); return ExitCode::from(2);
        }
        let platform_selection = match platform_only_selection(&args.deploy_dir) {
            Ok(selection) => selection,
            Err(error) => {
                rudroid_common::error!("jeloader: {error}");
                return ExitCode::FAILURE;
            }
        };
        let capabilities = match load_cli_kit(&args.deploy_dir, &platform_selection) {
            Ok(value) => value,
            Err(error) => { rudroid_common::error!("jeloader: {error}"); return ExitCode::FAILURE; }
        };
        if args.probe_vulkan {
            return match rudroid_unity_loader::probe_vulkan(&capabilities) {
                Ok(report) => {
                    eprintln!("[VULKAN-PROBE] driver={} version={}.{} guest_frames=0",report.video_driver,report.major,report.minor);
                    println!("RUDROID_VULKAN=1");
                    ExitCode::SUCCESS
                },
                Err(error) => { rudroid_common::error!("[VULKAN-PROBE] {error}"); ExitCode::FAILURE },
            };
        }
        return match rudroid_unity_loader::graphics_feature_tokens(&capabilities) {
            Ok(tokens) => { println!("{tokens}"); ExitCode::SUCCESS },
            Err(error) => { rudroid_common::error!("jeloader: {error}"); ExitCode::FAILURE },
        };
    }
    if args.check_shader_cache || args.precompile_shaders {
        let Some(config_path) = args.config_path.as_ref() else {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        };
        let mut config = match load_config(Some(config_path)) {
            Ok(Some(config)) => config,
            Ok(None) => return ExitCode::from(2),
            Err(code) => return code,
        };
        if let Some(root) = config.paths().game_files.map(PathBuf::from).filter(|p| p.is_dir()) {
            if let Ok(canonical) = root.canonicalize() {
                if let Err(error) = config.bind_game_paths(&canonical) {
                    rudroid_common::error!("jeloader: {error}");
                    return ExitCode::FAILURE;
                }
            }
        }
        let base_dir = config_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let resolve = |raw: PathBuf| {
            if raw.is_absolute() {
                raw
            } else {
                base_dir.join(raw)
            }
        };
        let cache_root = config
            .get_string("gpu.shaderCacheDir", "")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                config
                    .paths()
                    .android_cache
                    .map(|p| PathBuf::from(p).join("rudroid-shader-cache"))
            })
            .map(resolve);
        let Some(cache_root) = cache_root else {
            rudroid_common::error!(
                "[SHADER-CACHE] neither gpu.shaderCacheDir nor paths.android_cache is set"
            );
            return ExitCode::FAILURE;
        };
        let corpus_path = args
            .corpus_path
            .or_else(|| {
                config
                    .get_string("gpu.shaderCorpusPath", "")
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
            })
            .map(resolve)
            .unwrap_or_else(|| cache_root.join("corpus.rshc"));
        let platform_selection = match platform_only_selection(&args.deploy_dir) {
            Ok(selection) => selection,
            Err(error) => {
                rudroid_common::error!("[SHADER-CACHE] {error}");
                return ExitCode::FAILURE;
            }
        };
        let capabilities = match load_cli_kit(&args.deploy_dir, &platform_selection) {
            Ok(value) => value,
            Err(error) => {
                rudroid_common::error!("[SHADER-CACHE] {error}");
                return ExitCode::FAILURE;
            }
        };
        return match rudroid_unity_loader::run_shader_cache(
            &capabilities,
            &config,
            &cache_root,
            &corpus_path,
            args.check_shader_cache,
        ) {
            Ok(report) => {
                if !args.check_shader_cache
                    && report.status == rudroid_common::sdl_abi::SHADER_CACHE_STATUS_OK
                {
                    println!(
                        "SHADER_CACHE_DONE total={} compiled={} cached={} failed={}",
                        report.total, report.compiled, report.cached, report.failed
                    );
                }
                ExitCode::from(report.status.clamp(0, 255) as u8)
            }
            Err(error) => {
                rudroid_common::error!("[SHADER-CACHE] {error}");
                ExitCode::FAILURE
            }
        };
    }
    let config = match load_config(args.config_path.as_ref()) {
        Ok(config) => config,
        Err(code) => return code,
    };

    if let Some(config) = &config {
        if let Err(err) = config.render_dimensions() {
            rudroid_common::error!("jeloader: {err}");
            return ExitCode::FAILURE;
        }
        if let Err(err) = config.memory_policy() {
            rudroid_common::error!("jeloader: {err}");
            return ExitCode::FAILURE;
        }
        // Engine-specific HostConfig checks (Unity startup / Mono) run through
        // EngineProfile::validate_config after register-JNI.
    }

    // Run mode boots a guest: without a Host Config there is nothing to
    // bring up (guest paths, plugin getters and the package gate read it).
    let Some(mut config) = config else {
        rudroid_common::error!(
            "jeloader: run mode requires --config \
             (guest paths and plugin config getters read it)"
        );
        return ExitCode::FAILURE;
    };

    // The C host changes cwd to game_files before native constructors and
    // JNI preparation. Keep deployed-library and game-root paths absolute
    // so relative CLI inputs cannot become gamedata/gamedata after chdir.
    if let Some(root) = config.paths().game_files.map(PathBuf::from).filter(|p| p.is_dir()) {
        let setup = || -> std::io::Result<(PathBuf, PathBuf)> {
            let cwd = std::env::current_dir()?;
            let deploy = if args.deploy_dir.is_absolute() { args.deploy_dir.clone() } else { cwd.join(&args.deploy_dir) };
            Ok((deploy, root.canonicalize()?))
        };
        let (deploy, root) = match setup() {
            Ok(paths) => paths,
            Err(error) => { rudroid_common::error!("jeloader: game working directory: {error}"); return ExitCode::FAILURE; }
        };
        if let Err(error) = config.bind_game_paths(&root) {
            rudroid_common::error!("jeloader: {error}");
            return ExitCode::FAILURE;
        }
        if let Err(error) = std::env::set_current_dir(&root) {
            rudroid_common::error!("jeloader: cannot enter paths.game_files: {error}");
            return ExitCode::FAILURE;
        }
        args.deploy_dir = deploy;
        rudroid_common::diagnostic!("[PATHS] game working directory: {}", root.display());
        if rudroid_common::logging::diagnostics_enabled() {
            let paths = config.paths();
            rudroid_common::diagnostic!("[PATHS] OBB={:?} sources={:?} files={:?} external={:?}",
                paths.android_obb_dirs, paths.android_source_dirs, paths.android_files, paths.android_external_files);
        }
    }

    // Install before any plugin phase runs so config getters observe it
    // (ticket 44: the review probe read the fallback because this was never
    // wired).
    if let Err(err) = host_api::install_config(Some(config.clone())) {
        rudroid_common::error!("jeloader: {err}");
        return ExitCode::FAILURE;
    }
    let memory = host_api::memory_policy();
    host_api::loader_log("MEMORY", &format!(
        "mode={} stream_buffer_bytes={} stream_buffer_budget_mib={} preload_audio={}",
        memory.mode.as_str(), memory.stream_buffer_bytes,
        memory.stream_buffer_budget_mib, memory.preload_audio
    ));

    let selection = match Selection::from_config(&config) {
        Ok(selection) => selection,
        Err(err) => {
            rudroid_common::error!("jeloader: {err}");
            return ExitCode::FAILURE;
        }
    };
    let capabilities = match load_cli_kit(&args.deploy_dir, &selection) {
        Ok(capabilities) => capabilities,
        Err(err) => {
            rudroid_common::error!("jeloader: {err}");
            return ExitCode::FAILURE;
        }
    };
    let package = config.package().package_name;
    let capabilities = match bring_up(capabilities, package.as_deref()) {
        Ok(ok) => ok,
        Err(err) => {
            rudroid_common::error!("jeloader: {err}");
            return ExitCode::FAILURE;
        }
    };
    if rudroid_common::logging::diagnostics_enabled() { print_descriptors(&capabilities); }

    if let Some(profile) = runtime::registered_profile() {
        if let Some(validate) = profile.validate_config {
            if validate(Some(host_api::table())) != 0 {
                rudroid_common::error!(
                    "jeloader: engine profile validate_config refused the Host Config"
                );
                return ExitCode::FAILURE;
            }
        }
    }

    // JNI_OnLoad/bootstrap can start services before initJni. Ordinary early
    // failures must still join those owners before this process returns.
    let mut services = CoreServicesCleanup {
        capabilities: &capabilities,
        armed: true,
        guest_entered: false,
    };
    // The selected platform adapter creates/validates the host session before
    // guest code runs. Native display details stay out of the boot sequence.
    if let Err(err) = rudroid_unity_loader::host_platform::bring_up_host_session(&capabilities, &config) {
        rudroid_common::error!("jeloader: {err}");
        return ExitCode::FAILURE;
    }

    let plan = match GuestPlan::from_config(&config) {
        Ok(plan) => plan,
        Err(err) => {
            rudroid_common::error!("jeloader: {err}");
            return ExitCode::FAILURE;
        }
    };

    // The profile lifecycle (ticket 53), in the reference bring-up order
    // (reference main.cpp): prepare constructs the engine session BEFORE any
    // guest module is mapped; bootstrap (`NativeLoader.load`) and run (the
    // render loop) follow the guest bring-up. A profile that never deployed,
    // never registered, or fails any phase exits non-zero naming the stage —
    // the engine is never reported started on a stub.
    if let Err(err) = runtime::prepare_engine_runtime(&capabilities) {
        rudroid_common::error!("jeloader: {err}");
        return ExitCode::FAILURE;
    }
    // Even a partial map/JNI_OnLoad can register process finalizers. After
    // explicit cleanup, failed launches must use the same terminal boundary as
    // successful runs; host atexit must not re-enter retired Unity state.
    let events = match bring_up_cli_guest(&capabilities, &plan, || services.guest_entered = true) {
        Ok(events) => events,
        Err(err) => {
            rudroid_common::error!("jeloader: {err}");
            return ExitCode::FAILURE;
        }
    };
    for event in &events {
        if rudroid_common::logging::diagnostics_enabled() { println!(
            "guest module {:?} mapped (report base=0x{:x})",
            event.kind, event.base
        ); }
    }
    let native_lib_dir = config
        .get_string("paths.library", "lib/arm64-v8a")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "lib/arm64-v8a".to_owned());
    if let Err(err) = runtime::bootstrap_engine_runtime(&capabilities, &native_lib_dir) {
        rudroid_common::error!("jeloader: {err}");
        return ExitCode::FAILURE;
    }
    let completion = match runtime::run_engine_runtime(&capabilities) {
        Ok(completion) => completion,
        Err(err) => {
            rudroid_common::error!("jeloader: {err}");
            return ExitCode::FAILURE;
        }
    };
    // Full teardown completed, or the explicitly selected process-exit path
    // kept native/service state pinned after the engine finished saving.
    // Neither case may run an additional cleanup cascade before _exit below.
    services.armed = false;
    if completion == runtime::EngineRunCompletion::ProcessExit {
        if rudroid_common::logging::diagnostics_enabled() { println!("result=process-exit saved=true"); }
    }
    if rudroid_common::logging::diagnostics_enabled() { println!("result=started capabilities={}", capabilities.len()); }
    rudroid_unity_loader::terminate_completed_guest(&capabilities, 0)
}

struct CoreServicesCleanup<'a> {
    capabilities: &'a [rudroid_unity_loader::LoadedCapability],
    armed: bool,
    guest_entered: bool,
}
impl Drop for CoreServicesCleanup<'_> {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        use rudroid_common::jni_abi::shutdown_runtime_lifecycle;
        use rudroid_common::jni_env::JNI_VERSION_1_6;
        if let Some(env) = rudroid_unity_loader::host_api::table().java_vm()
            .and_then(|vm| vm.get_env(JNI_VERSION_1_6)) {
            // Idempotent after the profile's complete teardown. Pre-init
            // failures never touch Unity nativeDone; only Lifecycle closes.
            let _ = shutdown_runtime_lifecycle(env);
        }
        if self.guest_entered {
            rudroid_unity_loader::terminate_completed_guest(self.capabilities, 1);
        }
    }
}

fn print_descriptors(capabilities: &[rudroid_unity_loader::LoadedCapability]) {
    for capability in capabilities {
        print_descriptor(&capability.descriptor);
    }
}

fn print_descriptor(d: &rudroid_unity_loader::DescriptorInfo) {
    print!("{} kind={} build_id={}", d.id, d.kind, d.build_id);
    if let Some(package) = &d.target_package {
        print!(" target_package={package}");
    }
    if !d.required_plugins.is_empty() {
        print!(" requires={}", d.required_plugins.join(","));
    }
    println!();
}

fn platform_only_selection(deploy_dir: &std::path::Path) -> Result<Selection, String> {
    let entries = rudroid_common::scan_deploy_dir(deploy_dir).map_err(|e| e.to_string())?;
    let ids: Vec<String> = if entries.iter().any(|e| e.stem == "platform_sdl_runtime") {
        vec!["platform_sdl_runtime".into()]
    } else {
        entries
            .into_iter()
            .filter(|e| e.stem.starts_with("platform_"))
            .map(|e| e.stem)
            .collect()
    };
    Ok(Selection::Allowlist(ids))
}

fn load_cli_kit(
    deploy_dir: &std::path::Path,
    selection: &Selection,
) -> Result<Vec<rudroid_unity_loader::LoadedCapability>, rudroid_unity_loader::LoaderError> {
    // SAFETY: the operator-selected deploy directory is a trusted same-kit
    // native deployment; library handles stay pinned for process life.
    unsafe { load_deploy_dir(deploy_dir, selection) }
}

fn bring_up_cli_guest(
    deployed: &[rudroid_unity_loader::LoadedCapability],
    plan: &GuestPlan,
    entering: impl FnMut(),
) -> Result<Vec<guest::ModuleEvent>, guest::GuestError> {
    // SAFETY: CLI launches the operator-selected trusted Android package;
    // guest mappings and native ABI providers remain process-pinned.
    unsafe { guest::bring_up_observed(deployed, plan, entering) }
}
