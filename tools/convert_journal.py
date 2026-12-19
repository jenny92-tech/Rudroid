# INPUT:  Working Unity data tree, recipe_hash, actual params, tool identity, optional original source tree
# OUTPUT: .rudroid-convert.json gate decisions, cheap stamps, and task progress
# POS:    Own resume/invalidation layer above upstream .pmunity.json path-only done lists
# SPDX-License-Identifier: LicenseRef-Rudroid-NC-SourceShare-1.0
"""Conversion journal with recipe, parameter, tool and source invalidation."""
from __future__ import annotations

import json
import os
from pathlib import Path
import tempfile
import time
from typing import Any

if __package__:
    from .unity_assets import fingerprint
else:
    from unity_assets import fingerprint

JOURNAL = ".rudroid-convert.json"
UPSTREAM_JOURNAL = ".pmunity.json"
DEFAULT_IGNORE = frozenset({
    JOURNAL, UPSTREAM_JOURNAL, ".pmunity-work", ".rudroid-prepare-work",
    ".rudroid-prepare.lock", ".rudroid-prepare.json", ".rudroid-prepare-prev",
})


class JournalError(ValueError):
    """Resume is unsafe: recipe, params, tool or source inputs no longer match."""


def _reject(message: str) -> None:
    raise JournalError(message)


def journal_path(data_dir: Path) -> Path:
    return Path(data_dir) / JOURNAL


def _atomic_write(path: Path, payload: dict[str, Any]) -> None:
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, name = tempfile.mkstemp(dir=path.parent, prefix=".rudroid-convert-")
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            json.dump(payload, handle, ensure_ascii=False, indent=2, sort_keys=True)
            handle.write("\n")
        os.replace(name, path)
    finally:
        Path(name).unlink(missing_ok=True)


def _iter_regular_files(root: Path, ignored: frozenset[str]):
    root = Path(root)
    if root.is_symlink() or not root.is_dir():
        _reject(f"expected a regular directory: {root}")
    for path in sorted(root.rglob("*")):
        rel = path.relative_to(root).as_posix()
        top = rel.split("/", 1)[0]
        if top in ignored or path.name in ignored:
            continue
        if path.is_symlink():
            _reject(f"input contains a symlink: {path}")
        if path.is_dir():
            continue
        if not path.is_file():
            _reject(f"input contains a special file: {path}")
        yield rel, path


def stamp_tree(root: Path, *, ignore_names: frozenset[str] | None = None) -> dict[str, dict[str, Any]]:
    """Cheap identity: relative path → {bytes, mtime_ns}. Does not hash file contents."""
    ignored = ignore_names or DEFAULT_IGNORE
    entries: dict[str, dict[str, Any]] = {}
    for rel, path in _iter_regular_files(root, ignored):
        info = path.stat()
        entries[rel] = {"bytes": info.st_size, "mtime_ns": info.st_mtime_ns}
    return entries


def fingerprint_tree(root: Path, *, ignore_names: frozenset[str] | None = None) -> dict[str, dict[str, Any]]:
    """Relative-path → {sha256, bytes, mtime_ns} for regular files under root."""
    ignored = ignore_names or DEFAULT_IGNORE
    entries: dict[str, dict[str, Any]] = {}
    for rel, path in _iter_regular_files(root, ignored):
        digest = fingerprint(path)
        info = path.stat()
        entries[rel] = {
            "sha256": digest["sha256"],
            "bytes": digest["bytes"],
            "mtime_ns": info.st_mtime_ns,
        }
    return entries


def _stamps_from_fingerprints(entries: dict[str, dict[str, Any]]) -> dict[str, dict[str, Any]]:
    stamps: dict[str, dict[str, Any]] = {}
    for rel, item in entries.items():
        stamps[rel] = {"bytes": item.get("bytes"), "mtime_ns": item.get("mtime_ns")}
    return stamps


def sources_changed(recorded: dict[str, Any], source_root: Path, *, full: bool = False) -> bool:
    """True when originals no longer match the journal.

    Fast path compares path set plus size/mtime stamps. Full path re-hashes.
    Stamp mismatch always escalates to a content hash so a same-size rewrite
    with a preserved timestamp cannot silently pass.
    """
    previous = recorded or {}
    current_stamps = stamp_tree(source_root)
    previous_stamps = _stamps_from_fingerprints(previous) if previous else {}
    if not full and previous_stamps and previous_stamps == current_stamps and set(previous) == set(current_stamps):
        return False
    current = fingerprint_tree(source_root)
    comparable = {
        rel: {"sha256": item.get("sha256"), "bytes": item.get("bytes")}
        for rel, item in previous.items()
    }
    current_cmp = {
        rel: {"sha256": item.get("sha256"), "bytes": item.get("bytes")}
        for rel, item in current.items()
    }
    return comparable != current_cmp


def outputs_damaged(recorded: dict[str, Any], output_root: Path, *, full: bool = False) -> bool:
    """True when a recorded product is missing, truncated, or content-changed."""
    if not recorded:
        return False
    root = Path(output_root)
    for rel, item in recorded.items():
        path = root / rel
        if path.is_symlink() or not path.is_file():
            return True
        info = path.stat()
        stamp_ok = info.st_size == item.get("bytes") and info.st_mtime_ns == item.get("mtime_ns")
        if stamp_ok and not full:
            continue
        digest = fingerprint(path)
        if digest["sha256"] != item.get("sha256") or digest["bytes"] != item.get("bytes"):
            return True
    return False


def new_journal(
    *,
    recipe_hash: str,
    tool: dict[str, Any],
    sources: dict[str, dict[str, Any]],
    params_hash: str | None = None,
) -> dict[str, Any]:
    if not isinstance(recipe_hash, str) or len(recipe_hash) != 64:
        _reject("recipe_hash must be a 64-character hex digest")
    if params_hash is not None and (not isinstance(params_hash, str) or len(params_hash) != 64):
        _reject("params_hash must be a 64-character hex digest")
    payload = {
        "format": 1,
        "recipe_hash": recipe_hash,
        "tool": dict(tool),
        "sources": sources,
        "outputs": {},
        "tasks": {},
        "status": "in_progress",
        "updated_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    }
    if params_hash is not None:
        payload["params_hash"] = params_hash
    return payload


def load_journal(data_dir: Path) -> dict[str, Any] | None:
    path = journal_path(data_dir)
    if not path.is_file():
        return None
    payload = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(payload, dict):
        _reject(f"invalid journal root: {path}")
    return payload


def save_journal(data_dir: Path, payload: dict[str, Any]) -> Path:
    payload = dict(payload)
    payload["updated_at"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    path = journal_path(data_dir)
    _atomic_write(path, payload)
    return path


def _identity_mismatch(
    existing: dict[str, Any],
    *,
    recipe_hash: str,
    params_hash: str | None,
    tool: dict[str, Any] | None,
) -> str | None:
    if existing.get("recipe_hash") != recipe_hash:
        return (
            "convert recipe changed since the last run; rebuild from original inputs "
            f"(journal {existing.get('recipe_hash')}, current {recipe_hash})"
        )
    if params_hash is not None and existing.get("params_hash") not in (None, params_hash):
        return "convert parameters changed since the last run; rebuild from original inputs"
    if tool is not None:
        previous = existing.get("tool") or {}
        for key in ("upstream_revision", "tool_id", "entry"):
            if key in tool and previous.get(key) not in (None, tool.get(key)):
                return "convert tool identity changed since the last run; rebuild from original inputs"
    return None


def assert_resumable(
    data_dir: Path,
    *,
    recipe_hash: str,
    source_root: Path | None = None,
    params_hash: str | None = None,
    tool: dict[str, Any] | None = None,
) -> dict[str, Any] | None:
    """Return existing journal when resume is safe; None when starting fresh.

    Raises JournalError when an existing journal disagrees with the recipe,
    actual parameters, tool identity, or sources.
    """
    existing = load_journal(data_dir)
    if existing is None:
        return None
    mismatch = _identity_mismatch(
        existing, recipe_hash=recipe_hash, params_hash=params_hash, tool=tool,
    )
    if mismatch:
        _reject(mismatch)
    if source_root is not None and existing.get("sources"):
        if sources_changed(existing.get("sources") or {}, source_root):
            _reject(
                "original game data changed since the last run; rebuild from original inputs "
                f"instead of resuming {journal_path(data_dir)}"
            )
    return existing


def begin(
    data_dir: Path,
    *,
    recipe_hash: str,
    tool: dict[str, Any],
    source_root: Path | None = None,
    params_hash: str | None = None,
) -> dict[str, Any]:
    """Open or create a journal after assert_resumable rules."""
    sources = fingerprint_tree(source_root) if source_root is not None else {}
    existing = assert_resumable(
        data_dir,
        recipe_hash=recipe_hash,
        source_root=source_root,
        params_hash=params_hash,
        tool=tool,
    )
    if existing is not None:
        if existing.get("status") == "complete":
            if source_root is not None and sources_changed(existing.get("sources") or {}, source_root):
                _reject(
                    "original game data changed since the last run; rebuild from original inputs "
                    f"instead of resuming {journal_path(data_dir)}"
                )
            if outputs_damaged(existing.get("outputs") or {}, data_dir):
                _reject("prepared outputs are missing or damaged; rebuild from original inputs")
            return existing
        existing["tool"] = dict(tool)
        if params_hash is not None:
            existing["params_hash"] = params_hash
        if source_root is not None:
            existing["sources"] = sources
        save_journal(data_dir, existing)
        return existing
    payload = new_journal(
        recipe_hash=recipe_hash, tool=tool, sources=sources, params_hash=params_hash,
    )
    save_journal(data_dir, payload)
    return payload


def record_task(
    data_dir: Path,
    task_id: str,
    *,
    status: str,
    input_fingerprint: dict[str, Any] | None = None,
    output_fingerprint: dict[str, Any] | None = None,
) -> dict[str, Any]:
    payload = load_journal(data_dir)
    if payload is None:
        _reject(f"missing journal: {journal_path(data_dir)}")
    tasks = payload.setdefault("tasks", {})
    entry = {"status": status}
    if input_fingerprint is not None:
        entry["input_fingerprint"] = input_fingerprint
    if output_fingerprint is not None:
        entry["output_fingerprint"] = output_fingerprint
    tasks[task_id] = entry
    if status != "complete":
        payload["status"] = "in_progress"
    save_journal(data_dir, payload)
    return payload


def mark_complete(
    data_dir: Path,
    *,
    output_root: Path | None = None,
    output_names: list[str] | None = None,
) -> dict[str, Any]:
    payload = load_journal(data_dir)
    if payload is None:
        _reject(f"missing journal: {journal_path(data_dir)}")
    root = Path(output_root) if output_root is not None else Path(data_dir)
    outputs: dict[str, dict[str, Any]] = {}
    names = output_names if output_names is not None else []
    for rel in names:
        path = root / rel
        if path.is_symlink() or not path.is_file():
            _reject(f"prepared output missing: {path}")
        digest = fingerprint(path)
        info = path.stat()
        outputs[rel] = {
            "sha256": digest["sha256"],
            "bytes": digest["bytes"],
            "mtime_ns": info.st_mtime_ns,
        }
    payload["outputs"] = outputs
    payload["status"] = "complete"
    save_journal(data_dir, payload)
    return payload


def is_complete(
    data_dir: Path,
    *,
    recipe_hash: str | None = None,
    params_hash: str | None = None,
    tool: dict[str, Any] | None = None,
    source_root: Path | None = None,
    output_root: Path | None = None,
    full: bool = False,
) -> bool:
    payload = load_journal(data_dir)
    if payload is None or payload.get("status") != "complete":
        return False
    if recipe_hash is not None and payload.get("recipe_hash") != recipe_hash:
        return False
    if params_hash is not None and payload.get("params_hash") not in (None, params_hash):
        return False
    if tool is not None:
        previous = payload.get("tool") or {}
        for key in ("upstream_revision", "tool_id"):
            if key in tool and previous.get(key) not in (None, tool.get(key)):
                return False
    if source_root is not None and payload.get("sources"):
        if sources_changed(payload.get("sources") or {}, source_root, full=full):
            return False
    check_root = Path(output_root) if output_root is not None else Path(data_dir)
    if outputs_damaged(payload.get("outputs") or {}, check_root, full=full):
        return False
    return True
