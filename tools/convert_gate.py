#!/usr/bin/env python3
# INPUT:  convert.toml|json, Unity data directory, optional original source tree, optional upstream runner
# OUTPUT: materialize convert.json, journal gate, optional upstream convert, complete marker
# POS:    Host HOOK entry that wraps upstream convert with recipe/params/tool/source identity
# SPDX-License-Identifier: LicenseRef-Rudroid-NC-SourceShare-1.0
"""Gate conversion: refuse unsafe resume, then optionally invoke upstream pmunity convert."""
from __future__ import annotations

import argparse
import os
from pathlib import Path
import subprocess
import sys

if __package__:
    from . import convert_journal, convert_recipe
else:
    import convert_journal
    import convert_recipe

UPSTREAM_REVISION = "7f617e282953f8981ca4a38537277a8a9983ff90"


def parse_args(argv=None):
    parser = argparse.ArgumentParser(
        description="Materialize convert.toml, enforce .rudroid-convert.json, optionally run upstream convert.",
        allow_abbrev=False,
    )
    parser.add_argument("--recipe", type=Path, required=True, help="convert.toml or convert.json")
    parser.add_argument("--data", type=Path, required=True, help="Unity data directory to convert (work copy)")
    parser.add_argument("--source-root", type=Path, help="original unmodified inputs for fingerprinting")
    parser.add_argument("--emit", type=Path, help="where to write convert.json (default: beside recipe)")
    parser.add_argument("--run-upstream", action="store_true",
                        help="invoke `unity_port.py convert` after the journal gate")
    parser.add_argument("--pmunity-source", type=Path, default=os.environ.get("PMUNITY_SOURCE"),
                        help="PortMaster-Unity source for --run-upstream (or PMUNITY_SOURCE)")
    parser.add_argument("--set", dest="overrides", action="append", default=[], metavar="SECTION.KEY=VALUE")
    parser.add_argument("--steps", help="comma-separated upstream convert steps")
    parser.add_argument("--dry-run", action="store_true", help="only materialize + journal begin; do not mark complete")
    parser.add_argument("--output", action="append", default=[], metavar="REL",
                        help="required prepared output relative to --data; recorded at completion")
    return parser.parse_args(argv)


def _tool() -> dict[str, str]:
    return {
        "upstream_revision": UPSTREAM_REVISION,
        "tool_id": f"pmunity:{UPSTREAM_REVISION}",
        "entry": "convert_gate",
    }


def main(argv=None):
    args = parse_args(argv)
    if sys.version_info < (3, 11):
        print("convert_gate requires Python 3.11+", file=sys.stderr)
        return 2
    try:
        recipe = convert_recipe.materialize(args.recipe, args.emit)
        data = args.data.resolve(strict=True)
        source = args.source_root.resolve(strict=True) if args.source_root else None
        tool = _tool()
        params = convert_recipe.params_hash(
            recipe["recipe_hash"], steps=args.steps, overrides=args.overrides,
        )
        if convert_journal.is_complete(
            data,
            recipe_hash=recipe["recipe_hash"],
            params_hash=params,
            tool=tool,
            source_root=source,
        ):
            print(f"already complete: {convert_journal.journal_path(data)}")
            return 0
        convert_journal.begin(
            data,
            recipe_hash=recipe["recipe_hash"],
            tool=tool,
            source_root=source,
            params_hash=params,
        )
        if args.dry_run:
            print(f"recipe_hash={recipe['recipe_hash']}")
            print(f"params_hash={params}")
            print(f"convert_json={recipe['path']}")
            return 0
        if not args.run_upstream:
            raise ValueError("refusing to mark complete without --run-upstream or --dry-run")
        if not args.pmunity_source:
            raise ValueError("set --pmunity-source or PMUNITY_SOURCE for --run-upstream")
        entry = Path(__file__).resolve().with_name("unity_port.py")
        cmd = [
            sys.executable, str(entry), "--source", str(args.pmunity_source),
            "convert", str(data), "--config", str(recipe["path"]),
        ]
        if args.steps is not None:
            cmd.extend(("--steps", args.steps))
        for override in args.overrides:
            cmd.extend(("--set", override))
        convert_journal.record_task(data, "convert", status="running")
        status = subprocess.run(cmd).returncode
        if status:
            convert_journal.record_task(data, "convert", status="failed")
            return status if status > 0 else 128 - status
        convert_journal.record_task(data, "convert", status="complete")
        convert_journal.mark_complete(data, output_names=args.output)
        print(f"complete: {convert_journal.journal_path(data)}")
        print(f"recipe_hash={recipe['recipe_hash']}")
        print(f"params_hash={params}")
        return 0
    except (convert_journal.JournalError, ValueError, OSError) as exc:
        print(str(exc), file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
