# INPUT: Packaged evdev ABI and this session's live converter process.
# OUTPUT: Verified nonblocking descriptor for the converter's new keyboard.
# POS: Linux ARM64 Wine input ownership boundary.
import ctypes
import errno
import fcntl
import os
from pathlib import Path

Visit = ctypes.CFUNCTYPE(None, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_void_p)


class EventInventory:
    def __init__(self, library):
        self.lib = ctypes.CDLL(str(library))
        self.lib.rd_events.argtypes = (Visit, ctypes.c_void_p)
        self.lib.rd_event_open.argtypes = (ctypes.c_char_p, ctypes.c_char_p)
        self.kernel = ctypes.CDLL(None, use_errno=True)

    def snapshot(self):
        nodes = {}
        rc = self.lib.rd_events(Visit(lambda event, ident, name, _: nodes.update({(event, ident): name})), None)
        if rc < 0:
            raise OSError(-rc, os.strerror(-rc))
        return nodes

    def syscall_fd(self, number, *args):
        rc = self.kernel.syscall(number, *args)
        if rc < 0:
            error = ctypes.get_errno()
            raise OSError(error, os.strerror(error))
        return rc

    def owned_ids(self, pid):
        # AArch64 Linux pidfd_open/getfd duplicate the child's actual uinput
        # file description. Reopening /proc/PID/fd/N creates a different one.
        pidfd = self.syscall_fd(434, pid, 0)
        try:
            for entry in (Path("/proc") / str(pid) / "fd").iterdir():
                try:
                    if os.readlink(entry) not in ("/dev/uinput", "/dev/input/uinput"):
                        continue
                    fd = self.syscall_fd(438, pidfd, int(entry.name), 0)
                except (FileNotFoundError, ProcessLookupError):
                    continue
                except OSError as error:
                    if error.errno == errno.EBADF:
                        continue
                    raise
                try:
                    data = fcntl.ioctl(fd, 0x8040552C, bytes(64))  # UI_GET_SYSNAME(64)
                    yield data.split(b"\0", 1)[0]
                except OSError as error:
                    if error.errno not in (errno.ENOENT, errno.EINVAL, errno.ENOTTY):
                        raise
                finally:
                    os.close(fd)
        finally:
            os.close(pidfd)

    def open_keyboard(self, before, pid):
        candidates = [(e, i) for (e, i), name in self.snapshot().items()
                      if (e, i) not in before and name == b"Fake Keyboard Mouse"]
        if candidates:
            owned = set(self.owned_ids(pid))
            for event, ident in candidates:
                if ident in owned:
                    fd = self.lib.rd_event_open(event, ident)
                    if fd >= 0:
                        return fd
                    if -fd not in (errno.ENOENT, errno.ENODEV):
                        raise OSError(-fd, os.strerror(-fd))
        return None
