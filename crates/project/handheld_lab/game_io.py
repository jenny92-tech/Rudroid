#!/usr/bin/env python3
# INPUT:  One device session, a game-test action and explicit artifact path.
# OUTPUT: Provider inventory, simulated input or local screenshot.
# POS:    Owner-operated game testing without a resident network service.
"""Game input, screen capture and recorder controls for Linux handhelds."""
from __future__ import annotations
import argparse
import json
import os
import struct
import tempfile
import sys
import uuid
import zlib
from pathlib import Path

import diagnostics
from game_transport import (
    DEFAULT_TIMEOUT, AdbTransport, DockerTransport, LocalTransport, Result,
    SshTransport, Transport, required_endpoint, run_process,
)

def parse_capabilities(output: str) -> list[dict[str, str | bool]]:
    capabilities: list[dict[str, str | bool]] = []
    for line in output.splitlines():
        fields = line.split("\t", 3)
        if len(fields) != 4:
            continue
        name, available, provider, detail = fields
        capabilities.append(
            {
                "name": name,
                "available": available == "yes",
                "provider": provider,
                "detail": detail,
            }
        )
    return capabilities


def capture_to(
    transport: Transport, destination: Path, *, timeout: int = DEFAULT_TIMEOUT
) -> Result:
    remote_path = f"/tmp/handheld-devtools-{uuid.uuid4().hex}.png"
    provider = transport.provider_for("capture")
    capture = provider.agent(["capture", remote_path], timeout=timeout)
    if capture.returncode != 0:
        return capture
    destination.parent.mkdir(parents=True, exist_ok=True)
    pulled = provider.pull(remote_path, destination)
    cleanup = provider.agent(["cleanup-temp", remote_path]) if pulled.returncode == 0 else None
    if pulled.returncode == 0 and cleanup is not None and cleanup.returncode == 0:
        normalize_capture(destination)
    final_code = pulled.returncode if pulled.returncode != 0 else (cleanup.returncode if cleanup else 0)
    return Result(
        ["capture", remote_path, str(destination)],
        final_code,
        capture.stdout + pulled.stdout + (cleanup.stdout if cleanup else b""),
        capture.stderr + pulled.stderr + (cleanup.stderr if cleanup else b""),
        capture.duration_ms + pulled.duration_ms + (cleanup.duration_ms if cleanup else 0),
    )


def png_chunk(kind: bytes, data: bytes) -> bytes:
    payload = kind + data
    return struct.pack(">I", len(data)) + payload + struct.pack(">I", zlib.crc32(payload) & 0xFFFFFFFF)


def normalize_capture(path: Path) -> None:
    """Convert the tiny target-side PPM format to PNG without host dependencies."""
    content = path.read_bytes()
    if not content.startswith(b"P6\n"):
        return
    try:
        _magic, dimensions, maximum, pixels = content.split(b"\n", 3)
        width_text, height_text = dimensions.split()
        width = int(width_text)
        height = int(height_text)
        if maximum != b"255" or width <= 0 or height <= 0 or len(pixels) != width * height * 3:
            raise ValueError
    except (ValueError, TypeError):
        raise ValueError(f"invalid PPM capture: {path}") from None
    scanlines = b"".join(
        b"\x00" + pixels[row * width * 3 : (row + 1) * width * 3]
        for row in range(height)
    )
    png = b"\x89PNG\r\n\x1a\n"
    png += png_chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
    png += png_chunk(b"IDAT", zlib.compress(scanlines, 6))
    png += png_chunk(b"IEND", b"")
    path.write_bytes(png)


def clip_to(transport: Transport, destination: Path, seconds: int, rotation: str) -> Result:
    provider = transport.provider_for("clip")
    remote_path = f"/tmp/handheld-devtools-{uuid.uuid4().hex}.clip"
    capture = provider.agent(["clip", remote_path, str(seconds)], timeout=600)
    try:
        if capture.returncode:
            return capture
        encoding = capture.text_stdout().strip()
        if encoding not in ("mjpeg", "mp4"):
            raise ValueError("recorder returned an unknown media format")
        destination.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=destination.parent) as directory:
            raw = Path(directory) / ("capture." + encoding)
            pulled = provider.pull(remote_path, raw)
            if pulled.returncode:
                return pulled
            if encoding == "mp4" and rotation == "none":
                os.replace(raw, destination)
                return capture
            result = Path(directory) / "clip.mp4"
            command = ["ffmpeg", "-hide_banner", "-loglevel", "error"]
            if encoding == "mjpeg":
                command += ["-f", "mjpeg", "-framerate", "5"]
            command += ["-i", str(raw)]
            if rotation != "none":
                command += ["-vf", "transpose=" + rotation]
            encoded = run_process([*command, "-c:v", "libx264", "-pix_fmt", "yuv420p",
                                   "-movflags", "+faststart", str(result)], timeout=600)
            if encoded.returncode:
                return encoded
            os.replace(result, destination)
            return capture
    finally:
        provider.agent(["cleanup-temp", remote_path])


def emit_result(result: Result) -> int:
    sys.stdout.buffer.write(result.stdout)
    sys.stderr.buffer.write(result.stderr)
    return result.returncode


def add_provider_options(parser):
    parser.add_argument("--helper-dir", help="absolute target directory containing test helpers")
    parser.add_argument("--drm-device", help="capture a specified DRM card with KMS")
    parser.add_argument("--record-ffmpeg", help="absolute target ffmpeg path for the Pack recorder")


def configure_provider(args, transport):
    options = {}
    for attribute, name in (("helper_dir", "LAB_HELPERS"), ("drm_device", "HANDHELD_DEVTOOLS_DRM_DEVICE"),
                            ("record_ffmpeg", "REC_FFMPEG")):
        value = getattr(args, attribute, None)
        if value is None:
            continue
        if not value.startswith("/") or any(char in value for char in (":", "\n", "\0")):
            raise ValueError(f"{attribute.replace('_', '-')} requires an absolute target path")
        options[name] = value
    transport.provider_for("capture").probe_environment = options


def add_game_commands(commands):
    commands.add_parser("render-info")
    commands.add_parser("input-info")
    input_watch = commands.add_parser("input-watch")
    input_watch.add_argument("name")
    input_watch.add_argument("--timeout-ms", type=int, default=5000)
    input_watch.add_argument("--count", type=int, default=4)
    input_command = commands.add_parser("input")
    input_command.add_argument("button")
    input_command.add_argument("--hold-ms", type=int, default=80)
    input_start = commands.add_parser("input-start")
    input_start.add_argument("--mode", choices=("gamepad", "keyboard"), default="gamepad")
    commands.add_parser("input-stop")
    capture = commands.add_parser("capture")
    capture.add_argument("output", type=Path)
    touch = commands.add_parser("touch")
    touch.add_argument("x", type=int, choices=range(65536), metavar="X")
    touch.add_argument("y", type=int, choices=range(65536), metavar="Y")
    touch.add_argument("--hold-ms", type=int, default=80)
    clip = commands.add_parser("clip", help="retrieve an MP4 using the Pack recorder")
    clip.add_argument("output", type=Path)
    clip.add_argument("--seconds", type=int, default=5, choices=range(1, 31), metavar="1..30")
    clip.add_argument("--rotate", choices=("none", "clock", "cclock"), default="none")
    record = commands.add_parser("record")
    record.add_argument("action", choices=("probe", "start", "status", "stop"))


def game_command(args, transport):
    if args.command == "render-info":
        return emit_result(transport.agent(["render-info"]))
    if args.command == "input-info":
        return emit_result(transport.agent(["input-info"]))
    if args.command == "input-watch":
        return emit_result(
            transport.agent(
                ["input-watch", args.name, str(args.timeout_ms), str(args.count)],
                timeout=max(DEFAULT_TIMEOUT, args.timeout_ms // 1000 + 10),
            )
        )
    if args.command == "input":
        return emit_result(transport.agent(["input", args.button, str(args.hold_ms)]))
    if args.command == "input-start":
        return emit_result(transport.agent(["input-start", args.mode]))
    if args.command == "input-stop":
        return emit_result(transport.agent(["input-stop"]))
    if args.command == "capture":
        return emit_result(capture_to(transport, args.output.resolve()))
    if args.command == "touch":
        return emit_result(transport.agent(["touch", str(args.x), str(args.y), str(args.hold_ms)]))
    if args.command == "clip":
        return emit_result(clip_to(transport, args.output, args.seconds, args.rotate))
    if args.command == "record":
        return emit_result(transport.agent(["record", args.action], timeout=600))
    return None


def main():
    parser = argparse.ArgumentParser(prog="devtools", description=__doc__)
    parser.add_argument("--transport", choices=("local", "adb", "docker", "ssh"), default="local")
    parser.add_argument("--endpoint")
    add_provider_options(parser)
    parser.add_argument("--user", default="root")
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("probe")
    snapshot = commands.add_parser("snapshot", help="read current device performance counters")
    diagnose = commands.add_parser("diagnose", help="export read-only device diagnostics")
    diagnose.add_argument("--output", type=Path, required=True)
    for command in (snapshot, diagnose):
        command.add_argument("--pid", type=int, help="optional test process to account for")
        command.add_argument("--seconds", type=int, choices=range(1, 11), default=1)
    add_game_commands(commands)
    args = parser.parse_args()
    transport = None
    try:
        if args.transport == "local":
            transport = LocalTransport()
        else:
            endpoint = required_endpoint(args.endpoint)
            if args.transport == "ssh":
                transport = SshTransport(endpoint, args.user)
            elif args.transport == "adb":
                transport = AdbTransport(endpoint)
            else:
                transport = DockerTransport(endpoint)
        configure_provider(args, transport)
        if args.command == "probe":
            result = transport.agent(["capabilities"])
            if result.returncode:
                return emit_result(result)
            print(json.dumps({"target": transport.describe(), "capabilities": parse_capabilities(result.text_stdout())}, indent=2))
            return 0
        if args.command in ("snapshot", "diagnose"):
            report = diagnostics.collect(transport, args.seconds, args.pid)
            if args.command == "snapshot":
                print(diagnostics.readable(report), end="")
            else:
                args.output.mkdir(parents=True, exist_ok=True)
                directory = Path(tempfile.mkdtemp(prefix="handheld-", dir=args.output))
                diagnostics.write_report(report, directory)
                print(directory.resolve())
            return 0
        return game_command(args, transport)
    except (OSError, ValueError) as error:
        print(error, file=sys.stderr)
        return 2
    finally:
        if transport:
            transport.close()


if __name__ == "__main__":
    raise SystemExit(main())
