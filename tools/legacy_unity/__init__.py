# INPUT:  Unity Web Player containers, extracted SerializedFiles, managed assemblies
# OUTPUT: Inventory, reference maps, and API compatibility reports for offline migration
# POS:    Host-side baseline for Unity 3.x/4.x Web Player resource upgrade experiments
# SPDX-License-Identifier: LicenseRef-Rudroid-NC-SourceShare-1.0
"""Offline readers and scanners for legacy Unity Web Player packages."""

from .export_scene import export_scene
from .inventory import build_inventory
from .managed_scan import scan_managed_directory
from .references import build_reference_index
from .unityweb import UnityWebPackage, open_unityweb

__all__ = [
    "UnityWebPackage",
    "build_inventory",
    "build_reference_index",
    "export_scene",
    "open_unityweb",
    "scan_managed_directory",
]
