//! INPUT:  CLI subcommands (`apk inspect|extract`, `inspect`, `plugin-check`), work-dir and limit overrides
//! OUTPUT:  structured JSON diagnostics on stdout, extracted game payload or `analysis/*.json` bundle
//! POS:    standalone Rust CLI for offline Unity packaging & adaptation checks (zero user runtime deps)
#![forbid(unsafe_code)]

use rudroid_unity_tools::apk::{ExtractOptions, InspectOptions, PadLayout};
use rudroid_unity_tools::archive::zip::{parse_byte_size, ExtractLimits};
use rudroid_unity_tools::{apk, metadata, plugin};
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

fn print_usage() {
    eprintln!(
        "\
rudroid-unity-tools — offline Unity APK/XAPK, IL2CPP metadata & plugin validation CLI

Usage:
  rudroid-unity-tools apk inspect <file.apk|file.xapk> [--work-dir <dir>] [LIMITS]
  rudroid-unity-tools apk extract <file.apk|file.xapk> --out <dir> [--abi <abi>] [--preserve-apks] [--full-base] [--pad-layout assetpacks|flat] [--work-dir <dir>] [LIMITS]
  rudroid-unity-tools inspect <gamedata_dir> --output <analysis_dir>
  rudroid-unity-tools plugin-check <file_or_dir> [--analysis <analysis_dir>]
  rudroid-unity-tools --help | --version

Limit overrides (optional, suffixes K/M/G supported):
  --max-entries <N>         max ZIP entries (default: 32000)
  --max-member-bytes <SZ>   max single member uncompressed size (default: 512M)
  --max-total-bytes <SZ>    max total extracted/cumulative size (default: 4G)
  --max-temp-bytes <SZ>     max single temporary split APK size (default: 2G)"
    );
}

fn try_parse_limit_flag(
    args: &[String],
    i: &mut usize,
    limits: &mut ExtractLimits,
    work_dir: &mut Option<PathBuf>,
) -> Result<bool, String> {
    match args[*i].as_str() {
        "--work-dir" => {
            *i += 1;
            let v = args.get(*i).ok_or("--work-dir requires a directory path")?;
            *work_dir = Some(PathBuf::from(v));
            Ok(true)
        }
        "--max-entries" => {
            *i += 1;
            let v = args.get(*i).ok_or("--max-entries requires an integer")?;
            limits.max_entries = v
                .parse::<usize>()
                .map_err(|_| format!("invalid integer for --max-entries: `{v}`"))?;
            Ok(true)
        }
        "--max-member-bytes" => {
            *i += 1;
            let v = args.get(*i).ok_or("--max-member-bytes requires a size")?;
            limits.max_member_bytes = parse_byte_size(v)?;
            Ok(true)
        }
        "--max-total-bytes" => {
            *i += 1;
            let v = args.get(*i).ok_or("--max-total-bytes requires a size")?;
            limits.max_total_bytes = parse_byte_size(v)?;
            Ok(true)
        }
        "--max-temp-bytes" => {
            *i += 1;
            let v = args.get(*i).ok_or("--max-temp-bytes requires a size")?;
            limits.max_temp_bytes = parse_byte_size(v)?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let Some(cmd) = args.first().map(String::as_str) else {
        print_usage();
        return Ok(ExitCode::from(2));
    };
    match cmd {
        "-h" | "--help" | "help" => {
            print_usage();
            Ok(ExitCode::SUCCESS)
        }
        "-V" | "--version" => {
            println!("rudroid-unity-tools {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        "apk" => run_apk(&args[1..]),
        "inspect" => run_inspect(&args[1..]),
        "plugin-check" => run_plugin_check(&args[1..]),
        other => Err(format!("unknown subcommand `{other}` (run with --help)")),
    }
}

fn run_apk(args: &[String]) -> Result<ExitCode, String> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err("missing apk subcommand: expected `inspect` or `extract`".to_owned());
    };
    match sub {
        "inspect" => {
            let mut input: Option<PathBuf> = None;
            let mut opts = InspectOptions::default();
            let mut i = 1usize;
            while i < args.len() {
                if try_parse_limit_flag(args, &mut i, &mut opts.limits, &mut opts.work_dir)? {
                    i += 1;
                    continue;
                }
                match args[i].as_str() {
                    flag if flag.starts_with('-') => {
                        return Err(format!("unknown option for `apk inspect`: `{flag}`"));
                    }
                    pos => {
                        if input.is_some() {
                            return Err(format!("unexpected extra argument `{pos}`"));
                        }
                        input = Some(PathBuf::from(pos));
                    }
                }
                i += 1;
            }
            let input = input.ok_or("usage: rudroid-unity-tools apk inspect <file> [--work-dir <dir>]")?;
            let report = apk::inspect_container_with_options(&input, &opts)?;
            print!("{}", report.to_pretty_string());
            Ok(ExitCode::SUCCESS)
        }
        "extract" => {
            let mut input: Option<PathBuf> = None;
            let mut out_dir: Option<PathBuf> = None;
            let mut opts = ExtractOptions::new("arm64-v8a", false);
            let mut i = 1usize;
            while i < args.len() {
                if try_parse_limit_flag(args, &mut i, &mut opts.limits, &mut opts.work_dir)? {
                    i += 1;
                    continue;
                }
                match args[i].as_str() {
                    "--out" | "-o" => {
                        i += 1;
                        let v = args.get(i).ok_or("--out requires a directory path")?;
                        out_dir = Some(PathBuf::from(v));
                    }
                    "--abi" => {
                        i += 1;
                        let v = args.get(i).ok_or("--abi requires an ABI name")?;
                        opts.abi = v.clone();
                    }
                    "--preserve-apks" => {
                        opts.preserve_apks = true;
                    }
                    "--full-base" => {
                        opts.full_base = true;
                    }
                    "--pad-layout" => {
                        i += 1;
                        let v = args
                            .get(i)
                            .ok_or("--pad-layout requires `assetpacks` or `flat`")?;
                        opts.pad_layout = match v.as_str() {
                            "assetpacks" => PadLayout::AssetPacks,
                            "flat" => PadLayout::Flat,
                            other => {
                                return Err(format!(
                                    "invalid --pad-layout `{other}` (expected `assetpacks` or `flat`)"
                                ));
                            }
                        };
                    }
                    flag if flag.starts_with('-') => {
                        return Err(format!("unknown option for `apk extract`: `{flag}`"));
                    }
                    pos => {
                        if input.is_some() {
                            return Err(format!("unexpected extra argument `{pos}`"));
                        }
                        input = Some(PathBuf::from(pos));
                    }
                }
                i += 1;
            }
            let input = input.ok_or("missing input APK/XAPK file")?;
            let out_dir = out_dir.ok_or("missing required `--out <dir>`")?;
            let report = apk::extract_container_with_options(&input, &out_dir, &opts)?;
            print!("{}", report.to_pretty_string());
            Ok(ExitCode::SUCCESS)
        }
        other => Err(format!(
            "unknown apk subcommand `{other}` (expected `inspect` or `extract`)"
        )),
    }
}

fn run_inspect(args: &[String]) -> Result<ExitCode, String> {
    let mut gamedata: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--output" | "-o" => {
                i += 1;
                let v = args.get(i).ok_or("--output requires a directory path")?;
                output = Some(PathBuf::from(v));
            }
            flag if flag.starts_with('-') => {
                return Err(format!("unknown option for `inspect`: `{flag}`"));
            }
            pos => {
                if gamedata.is_some() {
                    return Err(format!("unexpected extra argument `{pos}`"));
                }
                gamedata = Some(PathBuf::from(pos));
            }
        }
        i += 1;
    }
    let gamedata =
        gamedata.ok_or("usage: rudroid-unity-tools inspect <gamedata> --output <dir>")?;
    let output = output.ok_or("missing required `--output <dir>`")?;
    let report = metadata::inspect_gamedata(&gamedata, &output)?;
    print!("{}", report.to_pretty_string());
    Ok(ExitCode::SUCCESS)
}

fn run_plugin_check(args: &[String]) -> Result<ExitCode, String> {
    let mut target: Option<PathBuf> = None;
    let mut analysis: Option<PathBuf> = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--analysis" | "-a" => {
                i += 1;
                let v = args.get(i).ok_or("--analysis requires a directory path")?;
                analysis = Some(PathBuf::from(v));
            }
            flag if flag.starts_with('-') => {
                return Err(format!("unknown option for `plugin-check`: `{flag}`"));
            }
            pos => {
                if target.is_some() {
                    return Err(format!("unexpected extra argument `{pos}`"));
                }
                target = Some(PathBuf::from(pos));
            }
        }
        i += 1;
    }
    let target =
        target.ok_or("usage: rudroid-unity-tools plugin-check <path> [--analysis <dir>]")?;
    let (ok, report) = plugin::check_plugins(&target, analysis.as_deref())?;
    print!("{}", report.to_pretty_string());
    Ok(if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::from(2)
        }
    }
}
