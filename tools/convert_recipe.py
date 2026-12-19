# INPUT:  convert.toml, port.toml [convert], or upstream convert.json
# OUTPUT: canonical convert.json payload and stable recipe_hash
# POS:    Rudroid authoring source of truth for conversion tasks; emits upstream-compatible JSON
# SPDX-License-Identifier: LicenseRef-Rudroid-NC-SourceShare-1.0
"""Normalize game conversion recipes without running the upstream converter."""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
import sys
from typing import Any

# Steps the pinned PortMaster-Unity converter understands in convert.json.
KNOWN_STEPS = (
    "shaders",
    "textures",
    "settings",
    "audio",
    "quality",
    "video",
    "lazy",
)
# Public prepare-manager tables stay on the authoring file; they are not
# conversion options and must not enter convert.json or recipe_hash.
PREPARE_KEYS = frozenset({"prepare"})
# Pinned convert CLI uses this list when convert.json omits `steps`.
# `quality` is optional and is not part of the undeclared default.
DEFAULT_STEPS = ("shaders", "textures", "settings", "audio")


def _reject(message: str) -> None:
    raise ValueError(message)


def _is_mapping(value: Any) -> bool:
    return isinstance(value, dict)


def _canonical_bytes(payload: dict[str, Any]) -> bytes:
    return json.dumps(payload, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode("utf-8")


def recipe_hash(payload: dict[str, Any]) -> str:
    """SHA-256 of the canonical JSON form. Changing any convert option changes the hash."""
    return hashlib.sha256(_canonical_bytes(payload)).hexdigest()


def params_hash(
    recipe_digest: str,
    *,
    steps: str | list[str] | None = None,
    overrides: list[str] | None = None,
) -> str:
    """Identity of the actual convert invocation, not only the authoring recipe."""
    payload = {
        "recipe_hash": recipe_digest,
        "steps": steps,
        "overrides": list(overrides or []),
    }
    return hashlib.sha256(_canonical_bytes(payload)).hexdigest()


def _normalize_steps(raw: Any) -> list[str]:
    if raw is None:
        return list(DEFAULT_STEPS)
    if isinstance(raw, str):
        steps = [part.strip() for part in raw.split(",") if part.strip()]
    elif isinstance(raw, (list, tuple)):
        steps = []
        for item in raw:
            if not isinstance(item, str) or not item.strip():
                _reject("convert steps must be non-empty strings")
            steps.append(item.strip())
    else:
        _reject("convert steps must be a list or comma-separated string")
    unknown = [step for step in steps if step not in KNOWN_STEPS]
    if unknown:
        _reject(f"unsupported convert steps: {', '.join(unknown)}")
    return steps


def normalize_recipe(data: dict[str, Any]) -> dict[str, Any]:
    """Accept native convert.toml tables or a port.toml `[convert]` wrapper."""
    if not _is_mapping(data):
        _reject("recipe root must be a table/object")
    source = data["convert"] if "convert" in data and _is_mapping(data["convert"]) else data
    if not _is_mapping(source):
        _reject("convert section must be a table/object")

    steps = _normalize_steps(source.get("steps"))
    payload: dict[str, Any] = {"steps": steps}
    for key, value in source.items():
        if key == "steps" or key in PREPARE_KEYS:
            continue
        if key in KNOWN_STEPS and not _is_mapping(value):
            _reject(f"convert.{key} must be a table/object")
        payload[key] = value
    # Drop the journal format constant if authors copied upstream JSON; recipe_hash
    # must reflect task options only.
    payload.pop("version", None)
    return payload


def load_recipe(path: Path) -> dict[str, Any]:
    path = Path(path)
    if path.is_symlink():
        _reject(f"symlink recipes are not allowed: {path}")
    if not path.is_file():
        _reject(f"recipe file not found: {path}")
    text = path.read_text(encoding="utf-8")
    suffix = path.suffix.casefold()
    if suffix == ".toml":
        if sys.version_info < (3, 11):
            _reject("convert.toml requires Python 3.11+ (tomllib)")
        import tomllib
        data = tomllib.loads(text)
    elif suffix == ".json":
        data = json.loads(text)
        if not _is_mapping(data):
            _reject("convert.json root must be an object")
    else:
        _reject(f"recipe must be .toml or .json: {path}")
    return normalize_recipe(data)


def emit_convert_json(payload: dict[str, Any], destination: Path) -> dict[str, Any]:
    """Write upstream-compatible convert.json and return {payload, recipe_hash, path}."""
    normalized = normalize_recipe(payload)
    digest = recipe_hash(normalized)
    destination = Path(destination)
    if destination.is_symlink():
        _reject(f"symlink outputs are not allowed: {destination}")
    destination.parent.mkdir(parents=True, exist_ok=True)
    tmp = destination.with_name(destination.name + ".tmp")
    tmp.write_text(json.dumps(normalized, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    tmp.replace(destination)
    return {"payload": normalized, "recipe_hash": digest, "path": destination}


def materialize(path: Path, destination: Path | None = None) -> dict[str, Any]:
    """Load convert.toml/json and write convert.json next to it (or to destination)."""
    path = Path(path)
    payload = load_recipe(path)
    out = Path(destination) if destination is not None else path.with_name("convert.json")
    result = emit_convert_json(payload, out)
    result["source"] = path
    return result
