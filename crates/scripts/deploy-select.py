#!/usr/bin/env python3
# INPUT:  cargo build output or selected kit, optionally locked by --expect-manifest,
#         capability id list or --from-profile file, an optional existing deploy dir's
#         .deploy-select-manifest.json, kit_markers.py, linux_abi.py
# OUTPUT:  deploy dir (exact member set of lib<id>.* plus optional loader exe) +
#         atomically written .deploy-select-manifest.json management manifest; exit 0 success / 1 id
#         unresolvable, test-build artifact or deploy failure / 2 bad arguments (incl. case-conflicting ids) or build dir error
# POS:    Deploy Selection copy tool: deploys a chosen capability subset into a run dir with an exact
#         member set; reselection replaces only the files it manages (ticket 58)
"""Deploy Selection: copy a chosen subset of built capabilities into a run dir.

The kit is built once; deployment copies. This script takes a build output
dir (e.g. `crates/target/docker-linux-arm64/target/release`), a destination run dir and a list of
capability ids (C++-style plugin ids, see crates/docs/SUPPORT.md) and copies
the matching dynamic libraries. It never compiles anything.

Usage:
    deploy-select.py --build <dir> --dest <dir> <id> [<id> ...] [--include-loader]
    deploy-select.py --build <dir> --dest <dir> --from-profile <file> [--include-loader]

Capability ids resolve to `lib<id>.so` (Linux) or `lib<id>.dylib` (macOS) in
the build dir; the other platform's extension is also accepted when present
(deploying a Linux kit from a macOS machine that only has the Linux guest
artifacts, for example). Every requested id must resolve or the script fails
without copying anything.

Ticket 58 semantics:

- Deployed file names equal the capability id: the loader allowlist
  (`[plugins].enabled`) and Deploy Selection profiles match file stems, so a
  member is always deployed as `lib<id>.<ext>`. The one id whose build
  artifact name differs is `reply_catalog` (crate `rudroid-android-reply-
  catalog` builds `librudroid_android_reply_catalog.so`); it is resolved
  through an explicit alias and deployed as `libreply_catalog.so` so the
  catalog stays independently distributable under its descriptor id
  (tickets 43/45).
- The destination's final member set is exactly the requested selection:
  re-selecting into an existing dir removes the script's previous members
  that the new selection no longer includes. Only files recorded in
  `.deploy-select-manifest.json` (written by this script) are ever removed —
  user data (gamedata, Host Configs, anything else) in the dest dir is never
  touched. A dir deployed by pre-58 versions has no manifest; unknown files
  are then left in place (remove them manually or deploy into a fresh dir).
- New members are staged in a sibling staging dir on the same filesystem and
  moved into place with atomic renames. The manifest is replaced atomically
  (temp file + fsync + rename): first as an intent record covering old and
  new members, finally as exactly what is on disk (stale members that could
  not be removed stay recorded and are retried). A redeploy while a loader
  is running from the same dir is not supported.
- Ids resolve case-exactly and case-variant duplicates are refused, so a
  case-insensitive filesystem (APFS/exFAT) cannot fold two members into one
  file. Manifest entries must be bare file names; a manifest naming paths
  (`../x`) or an unreadable one is refused before anything is touched.
- Artifacts exporting a test-only symbol (kit_markers.py: `cargo test`
  feature-unified builds) are refused; deploy from a `cargo build` output.
- Each Linux ELF member, including the loader, must carry exactly one
  distinct kit ID, identical across the selection. A selected source uses
  canonical names and its receipt is checked against the audited bytes.
  --expect-manifest also pins a selection to a trusted deployment receipt.
- Linux ELF members must pass the static ARM64/glibc audit before any copy;
  default maximum direct glibc requirement is 2.28 (`--max-glibc` can lower it).
  Host SDL/EGL/driver dependencies still need target-side verification.
- The loader executable is NOT part of the capability set (it has no
  capability id). Pass `--include-loader` to also copy `rudroid-unity-
  loader` from the build dir; it is then tracked like a member.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import sys
import tempfile
from pathlib import Path

from kit_markers import production_build_issue
from linux_abi import AbiError, DEFAULT_GLIBC_MAX, audit_elf, version_tuple

MANIFEST_NAME = ".deploy-select-manifest.json"
MANIFEST_FORMAT = 1
LOADER_NAME = "jeloader"
KIT_ID_RE = re.compile(rb"rust-kit-[0-9a-f]{16}(?:-ci-[0-9A-Za-z._-]{1,64})?")

# Ids whose build artifact name differs from the deployed `lib<id>.<ext>`
# convention. Keys are capability ids (descriptor ids, see
# crates/docs/SUPPORT.md); values are the crate lib names in the build dir.
ID_ARTIFACT_ALIASES = {
    "reply_catalog": "rudroid_android_reply_catalog",
}


def ids_from_profile(profile: Path) -> list[str]:
    ids: list[str] = []
    for raw in profile.read_text(encoding="utf-8").splitlines():
        line = raw.split("#", 1)[0].strip()
        if line:
            ids.append(line)
    return ids


class DeployError(Exception):
    """A deploy that must stop; `code` is the process exit status."""

    def __init__(self, message: str, code: int = 1):
        super().__init__(message)
        self.code = code


def is_plain_name(name: str) -> bool:
    """A bare file name inside the dest dir: no separators, no `.`/`..`."""
    return (
        bool(name)
        and name not in (".", "..")
        and "/" not in name
        and "\\" not in name
        and "\0" not in name
    )


def read_manifest(manifest_path: Path) -> dict:
    """Destinations can have incomplete intent records. Never follow paths
    from a manifest outside the managed directory."""
    if manifest_path.is_symlink():
        raise DeployError(f"expected a regular deploy manifest: {manifest_path}")
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as err:
        raise DeployError(
            f"cannot read deploy manifest {manifest_path}: {err}"
        )
    if not isinstance(manifest, dict):
        manifest = {}
    managed = manifest.get("managed")
    if manifest.get("format") != MANIFEST_FORMAT or not isinstance(managed, list):
        raise DeployError(f"unsupported deploy manifest format: {manifest_path}")
    invalid = [name for name in managed if not isinstance(name, str) or not is_plain_name(name)]
    if invalid:
        raise DeployError(
            f"deploy manifest {manifest_path} names entries outside the deploy dir: "
            + ", ".join(repr(name) for name in invalid)
            + "; refusing to touch them"
        )
    return manifest


def verify_receipt(path: Path, hashes: dict[str, str], kit_id: str | None, abi: dict) -> None:
    """A source may be a superset, but never an interrupted deployment.
    Verify the requested subset against freshly audited files, including
    reply_catalog under its deployed name, before writing anything."""
    receipt = read_manifest(path)
    ids, loader = receipt.get("ids"), receipt.get("loader")
    if (not isinstance(ids, list) or not all(isinstance(i, str) and is_plain_name(i) for i in ids)
            or len(set(ids)) != len(ids) or loader not in (None, LOADER_NAME)):
        raise DeployError(f"invalid deployment inventory: {path}")
    managed = receipt["managed"]
    expected = {f"lib{i}.so" if abi else f"lib{i}.dylib" for i in ids}
    if loader:
        expected.add(loader)
    recorded = receipt.get("sha256")
    if (len(managed) != len(expected) or set(managed) != expected
            or not isinstance(recorded, dict) or set(recorded) != expected
            or not hashes.keys() <= expected):
        raise DeployError(f"incomplete deployment manifest or missing members: {path}")
    if receipt.get("kit_id") != kit_id:
        raise DeployError(f"kit_id mismatch: {path}")
    for name, digest in hashes.items():
        if recorded[name] != digest:
            raise DeployError(f"sha256 mismatch for {name}: {path}")
    if abi:
        report = receipt.get("linux_abi")
        if (not isinstance(report, dict) or report.get("format") != 1
                or not isinstance(report.get("glibc_ceiling"), str)
                or version_tuple(report["glibc_ceiling"]) > version_tuple(DEFAULT_GLIBC_MAX)
                or not isinstance(report.get("members"), dict) or set(report["members"]) != expected
                or any(report["members"][name] != audit for name, audit in abi.items())):
            raise DeployError(f"missing or mismatched Linux ABI evidence: {path}")
        ceiling = version_tuple(report["glibc_ceiling"])
        if any(audit["glibc_max_required"] and version_tuple(audit["glibc_max_required"]) > ceiling
               for audit in abi.values()):
            raise DeployError(f"Linux ABI requirement exceeds recorded ceiling: {path}")


def write_manifest(
    dest: Path,
    managed: list[str],
    ids: list[str],
    loader: str | None,
    *,
    kit_id: str | None = None,
    version: str | None = None,
    release_tag: str | None = None,
    sha256: dict[str, str] | None = None,
    linux_abi: dict | None = None,
) -> None:
    """Atomically replace the manifest: temp file + fsync + rename (+ dir
    fsync), so a crash leaves the old or the new manifest, never a torn one."""
    manifest: dict = {"format": MANIFEST_FORMAT, "managed": managed, "ids": ids, "loader": loader}
    if kit_id is not None:
        manifest["kit_id"] = kit_id
    if version:
        manifest["version"] = version
    if release_tag:
        manifest["release_tag"] = release_tag
    if sha256 is not None:
        manifest["sha256"] = dict(sorted(sha256.items()))
    if linux_abi is not None:
        manifest["linux_abi"] = linux_abi
    fd, temp = tempfile.mkstemp(prefix=MANIFEST_NAME + ".", suffix=".tmp", dir=dest)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            handle.write(json.dumps(manifest, indent=2, sort_keys=True) + "\n")
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(temp, dest / MANIFEST_NAME)
    except BaseException:
        Path(temp).unlink(missing_ok=True)
        raise
    try:
        dir_fd = os.open(dest, os.O_RDONLY)
    except OSError:
        return
    try:
        os.fsync(dir_fd)
    except OSError:
        pass
    finally:
        os.close(dir_fd)


def resolve_artifact(build_dir: Path, cap_id: str, listing: set[str], selected: bool) -> Path | None:
    """Resolve case-exactly even on APFS/exFAT. Only raw builds use aliases."""
    stem = cap_id if selected else ID_ARTIFACT_ALIASES.get(cap_id, cap_id)
    for prefix in (("lib",) if selected else ("lib", "")):
        for extension in ("so", "dylib"):
            candidate = build_dir / f"{prefix}{stem}.{extension}"
            if candidate.name in listing and candidate.is_file():
                return candidate
    return None


def deploy(args: argparse.Namespace, ids: list[str]) -> int:
    build_dir = Path(args.build)
    if not build_dir.is_dir():
        raise DeployError(f"build dir is not a directory: {build_dir}", 2)

    bad_ids = [cap_id for cap_id in ids if not is_plain_name(cap_id)]
    if bad_ids:
        raise DeployError(
            "capability ids must be plain names: " + ", ".join(repr(i) for i in bad_ids), 2
        )
    # Case-variant duplicates collapse into one file on case-insensitive
    # destinations (the second rename would find its staging file gone).
    folded: dict[str, str] = {}
    for cap_id in ids:
        other = folded.setdefault(cap_id.casefold(), cap_id)
        if other != cap_id:
            raise DeployError(
                f"capability ids {other!r} and {cap_id!r} differ only in case; "
                "ids are exact file stems — select one", 2
            )

    listing = {entry.name for entry in build_dir.iterdir()}
    selected = MANIFEST_NAME in listing
    resolved: list[tuple[str, Path]] = []
    missing: list[str] = []
    for cap_id in ids:
        artifact = resolve_artifact(build_dir, cap_id, listing, selected)
        if artifact is None:
            missing.append(cap_id)
        else:
            resolved.append((cap_id, artifact))
    if missing:
        raise DeployError(
            "no built artifact for capability id(s): "
            + ", ".join(missing)
            + f" — looked for lib<id>.so / lib<id>.dylib in {build_dir}; "
            "run `cargo build --workspace` first and check crates/docs/SUPPORT.md for exact ids"
        )

    # Deployed name is always lib<id>.<ext> (stem == id, loader contract);
    # a member whose build artifact carries a different name is renamed.
    members: list[tuple[str, Path]] = []
    for cap_id, artifact in resolved:
        deployed_name = f"lib{cap_id}{artifact.suffix}"
        members.append((deployed_name, artifact))
    if args.include_loader:
        loader = build_dir / LOADER_NAME
        if LOADER_NAME not in listing or not loader.is_file():
            raise DeployError(f"--include-loader requested but {loader} is missing; build the workspace")
        members.append((LOADER_NAME, loader))

    # Check the same bytes for Release symbols, kit identity, ABI and digest.
    # Every Linux member needs positive evidence even when *all* IDs are gone.
    member_sha256: dict[str, str] = {}
    member_ids: dict[str, str | None] = {}
    abi_members: dict[str, dict] = {}
    for name, artifact in members:
        if artifact.is_symlink():
            raise DeployError(f"refusing symlinked kit member: {artifact.name}")
        data = artifact.read_bytes()
        issue = production_build_issue(data)
        if issue:
            raise DeployError(f"refusing artifact without production Release identity: {artifact.name}: "
                              f"{issue} — rebuild through docker-rust.sh build --release")
        member_sha256[name] = hashlib.sha256(data).hexdigest()
        found = {match.decode("ascii") for match in KIT_ID_RE.findall(data)}
        if len(found) > 1:
            raise DeployError(f"refusing artifact with multiple kit ids: {artifact.name}")
        member_ids[name] = next(iter(found), None)
        is_linux = data.startswith(b"\x7fELF")
        if name != LOADER_NAME and is_linux != name.endswith(".so"):
            raise DeployError(f"binary platform and deployed extension disagree: {name}")
        if is_linux:
            if not found:
                raise DeployError(f"missing kit id in Linux member: {artifact.name}")
            if version_tuple(args.max_glibc) > version_tuple(DEFAULT_GLIBC_MAX):
                raise DeployError(f"Linux kit glibc ceiling may not exceed {DEFAULT_GLIBC_MAX}", 2)
            try:
                abi_members[name] = audit_elf(data, args.max_glibc)
            except AbiError as error:
                raise DeployError(f"Linux ABI audit rejected deployment: {artifact.name}: {error}") from error

    if abi_members and len(abi_members) != len(members):
        raise DeployError("cannot mix Linux and Mach-O members in one kit")
    if len(set(member_ids.values())) != 1:
        raise DeployError(f"refusing mixed-kit selection before staging: {member_ids}")
    kit_id = next(iter(member_ids.values()))
    source_version: str | None = None
    source_release_tag: str | None = None
    if selected:
        src_manifest = read_manifest(build_dir / MANIFEST_NAME)
        verify_receipt(build_dir / MANIFEST_NAME, member_sha256, kit_id, abi_members)
        if isinstance(src_manifest.get("version"), str) and src_manifest["version"]:
            source_version = src_manifest["version"]
        if isinstance(src_manifest.get("release_tag"), str) and src_manifest["release_tag"]:
            source_release_tag = src_manifest["release_tag"]
    if args.expect_manifest:
        exp_manifest = read_manifest(args.expect_manifest)
        verify_receipt(args.expect_manifest, member_sha256, kit_id, abi_members)
        if isinstance(exp_manifest.get("version"), str) and exp_manifest["version"]:
            source_version = exp_manifest["version"]
        if isinstance(exp_manifest.get("release_tag"), str) and exp_manifest["release_tag"]:
            source_release_tag = exp_manifest["release_tag"]

    linux_abi_report = (
        {
            "format": 1,
            "glibc_ceiling": args.max_glibc,
            "scope": "direct ELF requirements; audit target SDL/EGL/drivers separately",
            "members": dict(sorted(abi_members.items())),
        }
        if abi_members
        else None
    )
    if abi_members:
        print(f"Linux ABI audit: {len(abi_members)} ARM64 members, glibc ceiling {args.max_glibc} (direct dependencies)")
    if kit_id:
        print(f"kit_id={kit_id} members={len(members)}")

    dest = Path(args.dest)
    try:
        dest.mkdir(parents=True, exist_ok=True)
    except OSError as err:
        raise DeployError(f"cannot create deploy dir {dest}: {err}") from err
    receipt = dest / MANIFEST_NAME
    if receipt.exists() or receipt.is_symlink():
        previous_managed = read_manifest(receipt)["managed"]
    else:
        previous_managed = []
        selected_names = {name for name, _ in members}
        legacy_paths = [
            p.name
            for p in dest.iterdir()
            if p.is_file() and p.suffix in (".so", ".dylib") and p.name not in selected_names
        ]
        for subname in ("plugins", "gamepatchs"):
            subdir = dest / subname
            if subdir.is_dir():
                legacy_paths.extend(
                    f"{subname}/{p.name}"
                    for p in subdir.iterdir()
                    if p.is_file() and p.suffix in (".so", ".dylib")
                )
        legacy = sorted(legacy_paths)
        if legacy:
            print(
                "note: no deploy manifest in " + str(dest) + "; pre-58 deployment layout — "
                "leaving unknown member files in place: " + ", ".join(legacy)
            )

    new_managed = [name for name, _ in members]
    cap_ids = [cap_id for cap_id, _ in resolved]
    loader_name = LOADER_NAME if args.include_loader else None

    # Stage on the same filesystem as dest so every move is an atomic rename.
    staging = Path(tempfile.mkdtemp(prefix=".deploy-staging-", dir=dest))
    try:
        staged: list[tuple[Path, Path]] = []
        for deployed_name, artifact in members:
            source = staging / deployed_name
            shutil.copy2(artifact, source)
            if hashlib.sha256(source.read_bytes()).hexdigest() != member_sha256[deployed_name]:
                raise DeployError(f"kit member changed during staging: {artifact.name}")
            staged.append((source, dest / deployed_name))
        # Intent record before the first rename: whatever the moves leave on
        # disk is tracked, so a crash or a failed rename is cleaned by the
        # next deploy instead of orphaning new members.
        write_manifest(
            dest, list(dict.fromkeys(previous_managed + new_managed)), cap_ids, loader_name
        )
        placed: list[str] = []
        try:
            for source, target in staged:
                os.replace(source, target)
                placed.append(target.name)
                print(f"deployed {target.name} -> {target}")
        except OSError as err:
            write_manifest(
                dest, list(dict.fromkeys(previous_managed + placed)), cap_ids, loader_name
            )
            raise DeployError(f"cannot move {source.name} into {dest}: {err}")
    finally:
        shutil.rmtree(staging, ignore_errors=True)

    kept: list[str] = []
    for name in previous_managed:
        if name in new_managed:
            continue
        victim = dest / name
        # Case-insensitive dest: a stale `libFoo.so` may BE the new `libfoo.so`.
        if any(_same_file(victim, dest / member) for member in new_managed):
            continue
        try:
            victim.unlink(missing_ok=True)
            print(f"removed stale member {name}")
        except OSError as err:
            print(f"error: cannot remove stale managed member {name}: {err}", file=sys.stderr)
            kept.append(name)

    # The manifest records what is actually on disk: undeletable stale
    # members stay managed so the next deploy retries them.
    write_manifest(
        dest,
        new_managed + kept,
        cap_ids,
        loader_name,
        kit_id=kit_id,
        version=source_version,
        release_tag=source_release_tag,
        sha256=member_sha256,
        linux_abi=linux_abi_report,
    )
    if args.abi_report and linux_abi_report is not None:
        args.abi_report.write_text(
            json.dumps(linux_abi_report, indent=2, sort_keys=True) + "\n", encoding="utf-8"
        )
    return 1 if kept else 0


def _same_file(a: Path, b: Path) -> bool:
    try:
        return os.path.samefile(a, b)
    except OSError:
        return False


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--build", required=True, help="build output dir with the built kit")
    parser.add_argument("--dest", required=True, help="run dir to copy selected artifacts into")
    parser.add_argument("--from-profile", type=Path, help="file with one capability id per line")
    parser.add_argument("--max-glibc", default=DEFAULT_GLIBC_MAX,
                        help="maximum direct GNU ELF requirement; default 2.28, use e.g. 2.17 for older firmware")
    parser.add_argument("--expect-manifest", type=Path,
                        help="require selected members to match a trusted deploy-select manifest")
    parser.add_argument("--abi-report", type=Path,
                        help="optional path to also write standalone Linux ABI audit JSON")
    parser.add_argument(
        "--include-loader",
        action="store_true",
        help="also deploy the jeloader executable from the build dir",
    )
    parser.add_argument("ids", nargs="*", help="capability ids to deploy (see crates/docs/SUPPORT.md)")
    args = parser.parse_args()

    ids = list(args.ids)
    if args.from_profile:
        try:
            ids += ids_from_profile(args.from_profile)
        except OSError as err:
            print(f"error: cannot read profile {args.from_profile}: {err}", file=sys.stderr)
            return 2
    # Selection is a set; preserve the first occurrence's deployment order.
    ids = list(dict.fromkeys(ids))
    if not ids and not args.include_loader:
        parser.error("no capability ids given (arguments or --from-profile)")

    try:
        return deploy(args, ids)
    except DeployError as err:
        print(f"error: {err}", file=sys.stderr)
        return err.code
    except (OSError, AbiError) as err:
        print(f"error: {err}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
