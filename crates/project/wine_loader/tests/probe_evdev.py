"""Run explicitly on isolated Linux with /dev/uinput; creates no key presses."""
import errno
import fcntl
import os
from pathlib import Path
import struct
import subprocess
import sys
import time
from contextlib import ExitStack

if sys.argv[1:] == ["--child"]:
    with open("/dev/uinput", "wb", buffering=0) as device:
        fcntl.ioctl(device, 0x40045564, 1)
        fcntl.ioctl(device, 0x40045565, 30)
        fcntl.ioctl(device, 0x405c5503, struct.pack("HHHH80sI", 3, 1, 1, 1, b"Fake Keyboard Mouse", 0))
        fcntl.ioctl(device, 0x5501)
        print("ready", flush=True)
        sys.stdin.read()
    sys.exit()

from wine_evdev import EventInventory

inventory = EventInventory(Path(sys.argv[1]).resolve())
with ExitStack() as cleanup:
    def start():
        child = subprocess.Popen([sys.executable, __file__, "--child"], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        cleanup.callback(child.wait)
        cleanup.callback(child.stdin.close)
        assert child.stdout.readline() == b"ready\n"
        return child

    old = start()
    before = inventory.snapshot()
    assert inventory.open_keyboard(before, old.pid) is None
    foreign = start()
    assert inventory.open_keyboard(before, old.pid) is None
    own = start()
    fd = inventory.open_keyboard(before, own.pid)
    assert fd is not None
    os.close(fd)
    old_ids = set(inventory.owned_ids(own.pid))
    event, ident = next(key for key in inventory.snapshot() if key[1] in old_ids)
    own.stdin.close()
    own.wait()
    assert inventory.lib.rd_event_open(event, ident) in (-errno.ENODEV, -errno.ENOENT)
    replacement = start()
    assert inventory.lib.rd_event_open(event, ident) in (-errno.ENODEV, -errno.ENOENT)
    fd = inventory.open_keyboard(before, replacement.pid)
    assert fd is not None
    os.close(fd)
    if os.getuid() == 0:
        pid = os.fork()
        if pid == 0:
            os.setgroups([])
            os.setgid(65534)
            os.setuid(65534)
            # The child no longer owns the converter or its uinput handle.
            try:
                inventory.open_keyboard(before, replacement.pid)
            except PermissionError:
                os._exit(0)
            os._exit(1)
        assert os.waitpid(pid, 0)[1] == 0
print("preexisting, concurrent owner, disappearance, reconnect and restricted reader passed")
