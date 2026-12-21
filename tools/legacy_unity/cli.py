# INPUT:  CLI arguments for inventory / reference / managed scans
# OUTPUT: JSON reports on stdout or --out path
# POS:    Host entry for legacy Unity Web Player baseline tools
# SPDX-License-Identifier: LicenseRef-Rudroid-NC-SourceShare-1.0
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

from .export_scene import export_scene
from .inventory import build_inventory, group_levels, write_report as write_inventory
from .managed_scan import load_level_mentions, scan_managed_directory, write_report as write_managed
from .references import build_reference_index, summarize_unresolved
from .unityweb import open_unityweb


def _print(data: dict, out: Path | None) -> int:
    text = json.dumps(data, indent=2, sort_keys=True) + "\n"
    if out is not None:
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(text, encoding="utf-8")
        print(out)
    else:
        sys.stdout.write(text)
    return 0


def cmd_unpack(args: argparse.Namespace) -> int:
    package = open_unityweb(args.source, payload_offset=args.payload_offset)
    written = package.extract_to(Path(args.out))
    return _print(
        {
            "engine_version": package.engine_version,
            "payload_offset": package.payload_offset,
            "member_count": len(written),
            "members": sorted(written),
            "out": str(Path(args.out)),
        },
        Path(args.report) if args.report else None,
    )


def cmd_inventory(args: argparse.Namespace) -> int:
    report = build_inventory(
        args.source,
        payload_offset=args.payload_offset,
        include_references=not args.no_refs,
    )
    report["levels"] = group_levels(report)
    if args.out:
        write_inventory(report, args.out)
        print(args.out)
        return 0
    return _print(report, None)


def cmd_refs(args: argparse.Namespace) -> int:
    try:
        import UnityPy
    except ImportError as exc:  # pragma: no cover
        raise SystemExit(f"UnityPy is required: {exc}") from exc
    env = UnityPy.load(str(args.source))
    assets = list(env.assets)
    if args.name_prefix:
        assets = [
            asset
            for asset in assets
            if str(getattr(asset, "name", "")).startswith(args.name_prefix)
        ]
    class_ids = set(args.class_id) if args.class_id else None
    index = build_reference_index(assets, class_ids=class_ids)
    report = {
        "source": str(args.source),
        "asset_filter": {
            "name_prefix": args.name_prefix,
            "class_ids": sorted(class_ids) if class_ids else None,
            "asset_count": len(assets),
        },
        "object_count": len(index.objects),
        "edge_count": len(index.edges),
        "unresolved": summarize_unresolved(index, limit=args.limit),
        "externals_by_file": index.externals_by_file,
    }
    return _print(report, Path(args.out) if args.out else None)


def cmd_managed(args: argparse.Namespace) -> int:
    report = scan_managed_directory(args.managed, target_managed=args.target_managed)
    report["load_level_string_candidates"] = load_level_mentions(args.managed)
    if args.out:
        write_managed(report, args.out)
        print(args.out)
        return 0
    return _print(report, None)


def cmd_export_scene(args: argparse.Namespace) -> int:
    manifest = export_scene(
        args.data,
        level=args.level,
        out_dir=args.out,
        max_meshes=args.max_meshes,
        include_combined=not args.skip_combined,
    )
    return _print(manifest, Path(args.report) if args.report else None)


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="legacy_unity",
        description="Read-only inventory and compatibility scans for Unity Web Player packages.",
        allow_abbrev=False,
    )
    sub = parser.add_subparsers(dest="command", required=True)

    unpack = sub.add_parser("unpack", help="Extract UnityWeb members to a directory")
    unpack.add_argument("source", type=Path)
    unpack.add_argument("--out", type=Path, required=True)
    unpack.add_argument("--payload-offset", type=int, default=None)
    unpack.add_argument("--report", type=Path, default=None)
    unpack.set_defaults(func=cmd_unpack)

    inventory = sub.add_parser("inventory", help="Enumerate files, types, and references")
    inventory.add_argument("source", type=Path)
    inventory.add_argument("--out", type=Path, default=None)
    inventory.add_argument("--payload-offset", type=int, default=None)
    inventory.add_argument(
        "--no-refs",
        action="store_true",
        help="skip typetree PPtr walk (faster type/pathID census)",
    )
    inventory.set_defaults(func=cmd_inventory)

    refs = sub.add_parser("refs", help="Build cross-file PPtr reference report")
    refs.add_argument("source", type=Path)
    refs.add_argument("--out", type=Path, default=None)
    refs.add_argument("--limit", type=int, default=50)
    refs.add_argument("--name-prefix", default=None, help="only assets whose name starts with this prefix")
    refs.add_argument(
        "--class-id",
        type=int,
        action="append",
        default=None,
        help="limit to Unity class IDs (repeatable); e.g. 1=GameObject 4=Transform",
    )
    refs.set_defaults(func=cmd_refs)

    managed = sub.add_parser("managed", help="Scan Managed assemblies for legacy API use")
    managed.add_argument("managed", type=Path)
    managed.add_argument("--target-managed", type=Path, default=None)
    managed.add_argument("--out", type=Path, default=None)
    managed.set_defaults(func=cmd_managed)

    export = sub.add_parser("export-scene", help="Export a level hierarchy, cameras, and OBJ meshes")
    export.add_argument("data", type=Path, help="extracted game Data directory")
    export.add_argument("--level", default="level1", help="SerializedFile name (default: level1)")
    export.add_argument("--out", type=Path, required=True)
    export.add_argument("--max-meshes", type=int, default=None)
    export.add_argument("--skip-combined", action="store_true", help="skip Unity static-batched Combined Mesh assets")
    export.add_argument("--report", type=Path, default=None, help="optional copy of the manifest JSON")
    export.set_defaults(func=cmd_export_scene)

    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    return int(args.func(args))


if __name__ == "__main__":  # pragma: no cover
    raise SystemExit(main())
