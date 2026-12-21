# INPUT:  UnityPy Environment / SerializedFiles
# OUTPUT: Asset lookup helpers and PPtr resolution across a loaded package
# POS:    Shared identity helpers for exporters and reference scans
# SPDX-License-Identifier: LicenseRef-Rudroid-NC-SourceShare-1.0
from __future__ import annotations

from pathlib import Path
from typing import Any

from .references import ObjectId, _external_names, resolve_pptr


class AssetIndex:
    def __init__(self, env: Any):
        self.env = env
        self.assets_by_name: dict[str, Any] = {}
        self._objects: dict[ObjectId, Any] = {}
        self._externals: dict[str, list[str]] = {}
        for asset in getattr(env, "assets", []) or []:
            name = Path(str(getattr(asset, "name", "unknown"))).name
            self.assets_by_name[name] = asset
            self.assets_by_name[str(getattr(asset, "name", name))] = asset
            self._externals[name] = _external_names(asset)
            for path_id, obj in (getattr(asset, "objects", {}) or {}).items():
                self._objects[ObjectId(name, int(path_id))] = obj

    def asset_name(self, asset: Any) -> str:
        return Path(str(getattr(asset, "name", "unknown"))).name

    def resolve(self, source_asset: Any, file_id: int, path_id: int) -> tuple[Any | None, ObjectId | None, str | None]:
        source_name = self.asset_name(source_asset)
        if source_name not in self._externals:
            self._externals[source_name] = _external_names(source_asset)
        target_id, external_name, is_null = resolve_pptr(
            source_name,
            file_id,
            path_id,
            objects=self._objects,
            externals=self._externals,
        )
        if is_null:
            return None, None, None
        if target_id is not None:
            return self._objects.get(target_id), target_id, external_name
        if external_name is not None:
            return None, ObjectId(external_name, int(path_id)), external_name
        if file_id == 0:
            return getattr(source_asset, "objects", {}).get(path_id), ObjectId(source_name, int(path_id)), None
        return None, None, None
