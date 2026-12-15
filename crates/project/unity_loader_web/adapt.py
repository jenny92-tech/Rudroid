"""Translate the launcher's Unity TOML to a private per-session snapshot."""
import json
import os
from pathlib import Path
import sys
import time

try:
    import tomllib
except ImportError:
    import tomli as tomllib

# js0 physical position -> SDL controller name used by Rudroid.
SLOTS = dict(south="a", east="b", west="x", north="y", start="start",
             select="select", l1="l1", r1="r1", up="dpup", down="dpdown",
             left="dpleft", right="dpright")
DIRECTIONS = ("up", "down", "left", "right")
ALIASES = {"select": "back", "leftshoulder": "l1", "rightshoulder": "r1"}


def controls_for(inputs, bindings):
    # Older packs relied on implicit arrows and right shoulder mouse.
    defaults = {"DPAD_" + d.upper(): d for d in DIRECTIONS}
    bindings = {**defaults, "BUTTON_R1": "mouse1", **bindings}
    remap = dict(inputs.get("remap", {}))
    for name, alias in ALIASES.items():
        if alias in remap:
            remap[name] = remap[alias]
    controls = {}
    for slot, name in SLOTS.items():
        if slot in DIRECTIONS:
            direction = inputs.get("dpad_remap", {}).get(slot, slot).lower()
            direction = (direction[5:] if direction.startswith("dpad_")
                         else direction.removeprefix("dp"))
            if direction not in DIRECTIONS:
                raise ValueError("invalid direction")
            name = "dp" + direction
            default = "DPAD_" + direction.upper()
        else:
            default = "BUTTON_" + name.upper()
        code = remap.get(name, default).upper().removeprefix("KEYCODE_")
        controls[slot] = bindings.get(code, "none")
    return controls


def translate(doc):
    gpu = doc.get("gpu", {})
    device = doc.get("device", {})
    legacy = doc.get("legacy", {})
    controls = controls_for(doc.get("input", {}), legacy.get("bindings", {}))
    width, height = gpu.get("renderWidth", 0), gpu.get("renderHeight", 0)
    percent = gpu.get("renderScalePercent", 100)
    sharp = gpu.get("renderScaleSharp", True)
    fps = doc.get("unity", {}).get("target_fps", 0)
    if (any(type(n) is not int for n in (width, height, percent, fps))
            or percent not in (50, 75, 100) or not isinstance(sharp, int)):
        raise ValueError("invalid graphics or FPS setting")
    if width == height == 0:
        width = device["displayWidth"] * percent // 100
        height = device["displayHeight"] * percent // 100
    if not (0 < width <= 4096 and 0 < height <= 4096 and 0 <= fps <= 240):
        raise ValueError("resolution or FPS outside supported range")
    mouse_start = legacy.get("mouse_on_start", False)
    if type(mouse_start) is not bool:
        raise ValueError("mouse_on_start must be boolean")
    return dict(mouse_start=int(mouse_start), input=controls, unity=dict(target_fps=fps),
                display=dict(render_width=width, render_height=height,
                             scale_mode=legacy.get("scale_mode", "aspect"),
                             filter="nearest" if sharp else "linear"))


def sync(source, target, watch):
    previous = None
    while True:
        try:
            data = source.read_bytes()
            if data != previous:
                previous = data
                snapshot = translate(tomllib.loads(data.decode("utf-8")))
                temp = target.with_suffix(".new")
                temp.write_text(json.dumps(snapshot), encoding="ascii")
                os.replace(temp, target)
        except (ValueError, OSError, KeyError, TypeError, AttributeError) as exc:
            if not watch:
                raise
            print("legacy config:", exc, file=sys.stderr)
        if not watch:
            return
        time.sleep(0.5)


if __name__ == "__main__":
    sync(Path(sys.argv[1]), Path(sys.argv[2]), "--watch" in sys.argv[3:])
