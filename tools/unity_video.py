"""Prepare a separate ARM64 Unity player for an NDK buffer-mode media backend.

Only reviewed players are accepted. The renderer stays unchanged. On Android
the GLES path normally hands a texture id to a Java SurfaceTexture. On Linux
the existing raw YUV path also works with the GLES uploader. Selecting it at
construction also avoids starting the Android video looper.
"""
import argparse
import hashlib
from pathlib import Path

# AndroidVideoMedia<NDK>::AndroidVideoMedia, Unity 2020.2.2f1.
# Match the complete binary AND a unique local instruction sequence. No
# offsets, title names, mount points, device or driver tests at runtime.
PLAYERS = {
    "19083b858d9dc6ae8dc323a28eec7de29dc6177343170e0d7facc890103406a7":
        "e7211e79acc5349e8c5922429135ebdd06423307a0b4e84fd4b308576f07bfb3",
}
CHECK = bytes.fromhex("08145eb9 1f550071 e8179f1a 68820939 a1000054 f37b42a9")
# cmp w8, w8 selects the same buffer path for every renderer. Both cset
# and the conditional branch consume the flags from this one comparison.
BUFFER = CHECK[:4] + bytes.fromhex("1f01086b") + CHECK[8:]


def prepare(player: bytes) -> bytes:
    key = hashlib.sha256(player).hexdigest()
    if key in PLAYERS.values():
        return player
    if key not in PLAYERS or player.count(CHECK) != 1 or player.index(CHECK) % 4:
        raise ValueError("unrecognized Unity player or media selector")
    output = player.replace(CHECK, BUFFER, 1)
    if hashlib.sha256(output).hexdigest() != PLAYERS[key]:
        raise ValueError("unexpected buffer-mode player digest")
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("destination", type=Path, help="new staged libunity.so")
    args = parser.parse_args()
    try:
        data = prepare(args.source.read_bytes())
        with args.destination.open("xb") as out:
            out.write(data)
    except (ValueError, OSError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
