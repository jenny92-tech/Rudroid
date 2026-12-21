#!/usr/bin/env python3
# INPUT:  ARM64 Release cargo build dir, optional `rudroid-unity-tools` binary, repo docs/licenses/tools/sdk and deploy-select.py
# OUTPUT: single unified audited Release tar.gz archive named by <YYYYMMDD>-<kit_short6>, SHA256SUMS.txt,
#         release-manifest.json and RELEASE_NOTES.md
# POS:    single release packager shared by local maintainer releases and GitHub Actions CI
"""Package a unified audited Rudroid ARM64 Release archive with date + kit build ID versioning.

The GitHub Release ships everything together in one archive (all runtime capabilities, optional
`libplugin_lua.so`, standalone `rudroid-unity-tools` CLI when built, `tools/rudroid_sdk.py`,
`handheld_probe`, `sdk/` docs/types/examples, and legal/audit files). Individual game deployments
stay opt-in: default staging omits `plugin_lua` unless explicitly selected for debugging or Lua scripts.
"""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

BASE_CAPABILITIES = (
    "platform_log_stderr",
    "android_base",
    "android_jni_vm",
    "reply_catalog",
    "android_elf_load",
    "android_bionic",
    "android_native_events",
    "android_media_fallback",
    "android_zlib",
    "android_assets",
    "platform_android_asset_packs",
    "platform_sdl_runtime",
    "unity_2021_3",
    "unity_2022_3",
    "unity_6",
    "unity_mono",
    "il2cpp_patch",
    "unity_memory_policy",
    "sdk_fmod",
    "sdk_xlua",
    "sdk_unity_burst",
    "sdk_unity_helpers",
    "sdk_google_gms",
    "sdk_google_play_core",
    "sdk_levelplay",
)

GAMEPATCH_CAPABILITIES = (
    "hollow_knight_viewport",
    "silksong_unity6",
    "soul_knight",
    "terraria_android",
    "vampire_survivors",
)

OPTIONAL_DEV_CAPABILITIES = ("plugin_lua",)
RELEASE_CAPABILITIES = BASE_CAPABILITIES + GAMEPATCH_CAPABILITIES + OPTIONAL_DEV_CAPABILITIES

KIT_HASH_RE = re.compile(r"rust-kit-([0-9a-f]{16})(?:-ci-([0-9A-Za-z._-]{1,64}))?")


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while chunk := f.read(65536):
            h.update(chunk)
    return h.hexdigest()


def git_head_sha(repo_root: Path) -> str:
    try:
        return subprocess.check_output(
            ["git", "--no-optional-locks", "-C", str(repo_root), "rev-parse", "HEAD"],
            stderr=subprocess.DEVNULL,
            text=True,
        ).strip()
    except (OSError, subprocess.CalledProcessError):
        return "unknown"


def run_deploy_select(
    deploy_script: Path,
    build_dir: Path,
    dest_dir: Path,
    abi_report: Path,
    capabilities: tuple[str, ...],
    max_glibc: str,
) -> dict:
    cmd = [
        sys.executable,
        str(deploy_script),
        "--build",
        str(build_dir),
        "--dest",
        str(dest_dir),
        "--include-loader",
        "--max-glibc",
        max_glibc,
        "--abi-report",
        str(abi_report),
        *capabilities,
    ]
    proc = subprocess.run(cmd, text=True, capture_output=True)
    if proc.returncode != 0:
        raise RuntimeError(
            f"deploy-select.py failed ({proc.returncode}):\n{proc.stdout}\n{proc.stderr}"
        )
    manifest_path = dest_dir / ".deploy-select-manifest.json"
    return json.loads(manifest_path.read_text(encoding="utf-8"))


def audit_standalone_binary(linux_abi_script: Path, binary_path: Path, max_glibc: str) -> None:
    cmd = [
        sys.executable,
        str(linux_abi_script),
        "--file",
        str(binary_path),
        "--max-glibc",
        max_glibc,
    ]
    proc = subprocess.run(cmd, text=True, capture_output=True)
    if proc.returncode != 0:
        raise RuntimeError(
            f"linux_abi.py failed for {binary_path} ({proc.returncode}):\n{proc.stdout}\n{proc.stderr}"
        )


def write_deterministic_tar_gz(src_dir: Path, archive_path: Path, top_prefix: str) -> None:
    tmp_path = archive_path.with_suffix(".tmp.tar.gz")
    try:
        with tarfile.open(tmp_path, "w:gz", compresslevel=6) as tf:
            all_paths = sorted(src_dir.rglob("*"), key=lambda p: p.relative_to(src_dir).as_posix())
            for p in all_paths:
                rel = p.relative_to(src_dir).as_posix()
                arcname = f"{top_prefix}/{rel}"
                ti = tf.gettarinfo(str(p), arcname=arcname)
                ti.uid = 0
                ti.gid = 0
                ti.uname = ""
                ti.gname = ""
                if p.is_dir():
                    ti.mode = 0o755
                    tf.addfile(ti)
                elif p.is_file():
                    ti.mode = 0o755 if os.access(p, os.X_OK) else 0o644
                    with p.open("rb") as f:
                        tf.addfile(ti, f)
        tmp_path.replace(archive_path)
    finally:
        if tmp_path.exists():
            tmp_path.unlink(missing_ok=True)


def copy_release_contents(
    repo_root: Path,
    stage_root: Path,
    *,
    kit_id: str,
    version: str,
    git_sha: str,
    repo_url: str,
    unity_tools_bin: Path | None,
) -> dict | None:
    for name in ("LICENSE", "NOTICE", "THIRD-PARTY-NOTICES"):
        src = repo_root / name
        if not src.is_file():
            raise RuntimeError(f"required legal file missing: {src}")
        shutil.copy2(src, stage_root / name)

    scripts_dir = stage_root / "scripts"
    scripts_dir.mkdir(parents=True, exist_ok=True)
    for name in ("deploy-select.py", "kit_markers.py", "linux_abi.py"):
        shutil.copy2(repo_root / "crates" / "scripts" / name, scripts_dir / name)

    tools_dir = stage_root / "tools"
    tools_dir.mkdir(parents=True, exist_ok=True)
    shutil.copy2(repo_root / "tools" / "rudroid_sdk.py", tools_dir / "rudroid_sdk.py")
    os.chmod(tools_dir / "rudroid_sdk.py", 0o755)

    probe_src = repo_root / "crates" / "project" / "handheld_probe"
    if probe_src.is_dir():
        probe_dst = tools_dir / "handheld_probe"
        shutil.copytree(
            probe_src,
            probe_dst,
            ignore=shutil.ignore_patterns("__pycache__", "*.pyc", "tests", ".DS_Store"),
        )

    sdk_src = repo_root / "sdk"
    if sdk_src.is_dir():
        shutil.copytree(
            sdk_src,
            stage_root / "sdk",
            ignore=shutil.ignore_patterns("__pycache__", ".DS_Store"),
        )

    unity_tools_info = None
    if unity_tools_bin is not None:
        bin_dir = stage_root / "bin"
        bin_dir.mkdir(parents=True, exist_ok=True)
        dst_bin = bin_dir / "rudroid-unity-tools"
        shutil.copy2(unity_tools_bin, dst_bin)
        os.chmod(dst_bin, 0o755)
        unity_tools_info = {
            "path": "bin/rudroid-unity-tools",
            "bytes": dst_bin.stat().st_size,
            "sha256": sha256_file(dst_bin),
        }

    (stage_root / "SOURCE.txt").write_text(
        f"project=Rudroid\n"
        f"version={version}\n"
        f"kit_id={kit_id}\n"
        f"git_commit={git_sha}\n"
        f"repository={repo_url}\n",
        encoding="utf-8",
    )
    return unity_tools_info


def build_release_notes(
    *,
    tag: str,
    version: str,
    kit_id: str,
    git_sha: str,
    max_glibc: str,
    archive_name: str,
    has_unity_tools: bool,
) -> str:
    tools_row = (
        "\n- `bin/rudroid-unity-tools`: standalone ARM64 Linux CLI (`apk inspect|extract`, `inspect`, `plugin-check`, no Python required)"
        if has_unity_tools
        else ""
    )
    return f"""# jeloader {tag}

- **Version**: `{version}`
- **Kit Build ID**: `{kit_id}`
- **Git Commit**: `{git_sha}`
- **Target ABI**: `ELF64 LE AArch64 GNU` (audited direct `GLIBC <= {max_glibc}`, Release markers verified)

## Unified Release Archive

- **`{archive_name}`** includes the complete audited ARM64 Release set in one package:
  - `kit/`: `jeloader` loader + all runtime capabilities + optional `libplugin_lua.so` + `.deploy-select-manifest.json` + `linux-abi.json`{tools_row}
  - `tools/rudroid_sdk.py` & `tools/handheld_probe/`: game inspection, static plugin check, subset staging and profiling
  - `sdk/`: documentation, LuaLS type definitions and L1/L2 examples
  - `scripts/`: `deploy-select.py`, `kit_markers.py`, `linux_abi.py`

> **Default game deployments stay lean**: `stage` omits `libplugin_lua.so` by default (zero extra memory/CPU/size when unused). To debug or add Lua scripts to a game, add `--with-lua` (or copy `kit/libplugin_lua.so` into `jeloader.runtime/`) and provide your Lua script — no rebuild or separate download needed.

## Quick Start (No Rust / No Docker Needed)

```sh
tar -xzf {archive_name}
cd jeloader-arm64-linux-{version}

# 1. Inspect unpacked Unity game data (IL2CPP metadata + SDK detection)
python3 tools/rudroid_sdk.py inspect /path/to/gamedata --output ./analysis

# 2. Validate TOML L1 rules or Lua plugin offline against metadata
python3 tools/rudroid_sdk.py plugin check ./sdk/examples/l1_l2_adapt.lua --analysis ./analysis

# 3. Stage a standard game run folder (default: omits optional plugin_lua)
python3 tools/rudroid_sdk.py stage --kit ./kit --unity 6 --out ./device-run

# 4. Stage with optional Lua plugin enabled for debugging / scripting:
python3 tools/rudroid_sdk.py stage --kit ./kit --unity 6 --with-lua --out ./device-debug
```

> First-party Rudroid code is licensed under `LICENSE` (noncommercial source-sharing); third-party components (`NOTICE`, `THIRD-PARTY-NOTICES`, including MIT Lua 5.4.7) retain their original licenses.
"""


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Audit and package a unified Rudroid ARM64 Release archive."
    )
    parser.add_argument("--build", required=True, type=Path, help="Path to Cargo Release build dir.")
    parser.add_argument("--out", required=True, type=Path, help="Destination directory for release artifacts.")
    parser.add_argument(
        "--unity-tools",
        type=Path,
        help="Optional path to ARM64 Release `rudroid-unity-tools` binary to audit and bundle under bin/.",
    )
    parser.add_argument(
        "--date",
        default=dt.datetime.now(dt.timezone.utc).strftime("%Y%m%d"),
        help="Release date stamp YYYYMMDD (default: UTC today).",
    )
    parser.add_argument("--max-glibc", default="2.28", help="Maximum allowed direct GLIBC version (default: 2.28).")
    parser.add_argument(
        "--repo-url",
        default="https://github.com/jenny92-tech/Rudroid",
        help="Public repository URL recorded in SOURCE.txt.",
    )
    parser.add_argument("--git-sha", help="Override git commit SHA (default: HEAD).")
    parser.add_argument("--github-output", type=Path, help="Optional $GITHUB_OUTPUT file to append outputs.")
    args = parser.parse_args(argv)

    if not re.fullmatch(r"\d{8}", args.date):
        print(f"error: --date must be YYYYMMDD, got {args.date!r}", file=sys.stderr)
        return 2

    repo_root = Path(__file__).resolve().parent.parent.parent
    deploy_script = repo_root / "crates" / "scripts" / "deploy-select.py"
    linux_abi_script = repo_root / "crates" / "scripts" / "linux_abi.py"
    build_dir = args.build.resolve()
    out_dir = args.out.resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    git_sha = args.git_sha or git_head_sha(repo_root)

    unity_tools_bin: Path | None = None
    if args.unity_tools is not None:
        unity_tools_bin = args.unity_tools.resolve()
        if not unity_tools_bin.is_file():
            print(f"error: --unity-tools binary not found: {unity_tools_bin}", file=sys.stderr)
            return 2
        audit_standalone_binary(linux_abi_script, unity_tools_bin, args.max_glibc)

    with tempfile.TemporaryDirectory(prefix="rudroid-release-stage-") as tmp:
        stage_root = Path(tmp) / "release"
        kit_dir = stage_root / "kit"
        kit_manifest = run_deploy_select(
            deploy_script,
            build_dir,
            kit_dir,
            kit_dir / "linux-abi.json",
            RELEASE_CAPABILITIES,
            args.max_glibc,
        )

        kit_id = str(kit_manifest.get("kit_id") or "")
        m = KIT_HASH_RE.fullmatch(kit_id)
        if not m:
            raise RuntimeError(f"unexpected kit_id format: {kit_id!r}")
        kit_hash = m.group(1)
        kit_short = kit_hash[:6]
        version = f"{args.date}-{kit_short}"
        tag = f"v{version}"

        # Stamp human-readable release version & tag into the kit receipt so downstream
        # staging (`deploy-select.py`, `rudroid_sdk.py stage`, Je Manager) preserves both
        # the version ordering and the low-level `kit_id` ABI identity.
        kit_manifest["version"] = version
        kit_manifest["release_tag"] = tag
        (kit_dir / ".deploy-select-manifest.json").write_text(
            json.dumps(kit_manifest, indent=2, sort_keys=True) + "\n",
            encoding="utf-8",
        )

        unity_tools_info = copy_release_contents(
            repo_root,
            stage_root,
            kit_id=kit_id,
            version=version,
            git_sha=git_sha,
            repo_url=args.repo_url,
            unity_tools_bin=unity_tools_bin,
        )

        archive_name = f"jeloader-arm64-linux-{version}.tar.gz"
        archive_path = out_dir / archive_name
        write_deterministic_tar_gz(stage_root, archive_path, f"jeloader-arm64-linux-{version}")

    archive_sha = sha256_file(archive_path)
    (out_dir / "SHA256SUMS.txt").write_text(
        f"{archive_sha}  {archive_name}\n",
        encoding="utf-8",
    )

    manifest = {
        "project": "rudroid",
        "tag": tag,
        "version": version,
        "date": args.date,
        "kit_id": kit_id,
        "kit_hash": kit_hash,
        "kit_short": kit_short,
        "git_commit": git_sha,
        "max_glibc": args.max_glibc,
        "default_stage_excludes": list(OPTIONAL_DEV_CAPABILITIES),
        "artifacts": [
            {
                "kind": "full",
                "file": archive_name,
                "bytes": archive_path.stat().st_size,
                "sha256": archive_sha,
                "includes_plugin_lua": True,
                "unity_tools": unity_tools_info,
                "capabilities": list(RELEASE_CAPABILITIES),
            }
        ],
    }
    (out_dir / "release-manifest.json").write_text(
        json.dumps(manifest, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )
    (out_dir / "RELEASE_NOTES.md").write_text(
        build_release_notes(
            tag=tag,
            version=version,
            kit_id=kit_id,
            git_sha=git_sha,
            max_glibc=args.max_glibc,
            archive_name=archive_name,
            has_unity_tools=unity_tools_info is not None,
        ),
        encoding="utf-8",
    )

    if args.github_output:
        with args.github_output.open("a", encoding="utf-8") as fh:
            fh.write(f"tag={tag}\n")
            fh.write(f"version={version}\n")
            fh.write(f"kit_id={kit_id}\n")
            fh.write(f"kit_hash={kit_hash}\n")
            fh.write(f"kit_short={kit_short}\n")
            fh.write(f"release_archive={archive_path}\n")

    print(json.dumps(manifest, indent=2, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
