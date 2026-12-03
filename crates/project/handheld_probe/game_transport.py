# INPUT:  Owner-selected local, Docker, SSH or ADB endpoint.
# OUTPUT: Probe execution and captured file retrieval for one endpoint.
# POS:    Standard-library transport shared with Pack's controller.
from __future__ import annotations

import shlex
import shutil
import subprocess
import tempfile
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Sequence

ROOT = Path(__file__).resolve().parent
DEFAULT_TIMEOUT = 120


@dataclass
class Result:
    command: list[str]
    returncode: int
    stdout: bytes
    stderr: bytes
    duration_ms: int

    def text_stdout(self) -> str:
        return self.stdout.decode("utf-8", errors="replace")

    def text_stderr(self) -> str:
        return self.stderr.decode("utf-8", errors="replace")


def run_process(
    command: Sequence[str],
    *,
    stdin: bytes | None = None,
    timeout: int = DEFAULT_TIMEOUT,
) -> Result:
    started = time.monotonic()
    try:
        completed = subprocess.run(
            list(command),
            input=stdin,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=timeout,
            check=False,
        )
    except FileNotFoundError as error:
        return Result(
            list(command),
            127,
            b"",
            f"command unavailable: {error}\n".encode(),
            round((time.monotonic() - started) * 1000),
        )
    except subprocess.TimeoutExpired as error:
        stdout = error.stdout if isinstance(error.stdout, bytes) else b""
        stderr = error.stderr if isinstance(error.stderr, bytes) else b""
        return Result(
            list(command),
            124,
            stdout,
            stderr + f"timed out after {timeout}s\n".encode(),
            round((time.monotonic() - started) * 1000),
        )
    return Result(
        list(command),
        completed.returncode,
        completed.stdout,
        completed.stderr,
        round((time.monotonic() - started) * 1000),
    )


class Transport:
    def __init__(self, endpoint: str | None):
        self.endpoint = endpoint
        self.probe_environment: dict[str, str] = {}

    def describe(self) -> dict[str, str]:
        raise NotImplementedError

    def agent(self, arguments: Sequence[str], timeout: int = DEFAULT_TIMEOUT) -> Result:
        raise NotImplementedError

    def probe_library(self) -> bytes:
        environment = "".join(f"export {key}={shlex.quote(value)}\n"
                              for key, value in self.probe_environment.items())
        return environment.encode() + (ROOT / "game-probe.sh").read_bytes() + (ROOT / "device-facts.sh").read_bytes()

    def probe_program(self) -> bytes:
        return self.probe_library() + (ROOT / "dispatch.sh").read_bytes()

    def pull(self, source: str, destination: Path) -> Result:
        raise NotImplementedError

    def provider_for(self, capability: str) -> "Transport":
        return self

    def close(self) -> None:
        pass


class LocalTransport(Transport):
    def __init__(self) -> None:
        super().__init__(None)

    def describe(self) -> dict[str, str]:
        return {"transport": "local", "endpoint": "local"}

    def agent(self, arguments: Sequence[str], timeout: int = DEFAULT_TIMEOUT) -> Result:
        return run_process(
            ["sh", "-s", "--", *arguments],
            stdin=self.probe_program(),
            timeout=timeout,
        )

    def copy(self, source: Path, destination: str) -> Result:
        started = time.monotonic()
        try:
            copy_path(source, Path(destination))
            return Result(
                ["copy", str(source), destination],
                0,
                b"",
                b"",
                round((time.monotonic() - started) * 1000),
            )
        except OSError as error:
            return Result(
                ["copy", str(source), destination],
                1,
                b"",
                f"{error}\n".encode(),
                round((time.monotonic() - started) * 1000),
            )

    def pull(self, source: str, destination: Path) -> Result:
        return self.copy(Path(source), str(destination))


class DockerTransport(Transport):
    def describe(self) -> dict[str, str]:
        return {"transport": "docker", "endpoint": required_endpoint(self.endpoint)}

    def agent(self, arguments: Sequence[str], timeout: int = DEFAULT_TIMEOUT) -> Result:
        return run_process(
            [
                "docker",
                "exec",
                "-i",
                required_endpoint(self.endpoint),
                "sh",
                "-s",
                "--",
                *arguments,
            ],
            stdin=self.probe_program(),
            timeout=timeout,
        )

    def pull(self, source: str, destination: Path) -> Result:
        return run_process(
            ["docker", "cp", f"{required_endpoint(self.endpoint)}:{source}", str(destination)],
            timeout=600,
        )


def endpoint_host_port(endpoint: str, default_port: int) -> tuple[str, int]:
    host, separator, port_text = endpoint.rpartition(":")
    if not separator:
        return endpoint, default_port
    if not host or not port_text.isdigit():
        raise ValueError(f"invalid endpoint: {endpoint}")
    port = int(port_text)
    if not 1 <= port <= 65535:
        raise ValueError(f"invalid endpoint port: {port}")
    return host, port


class SshTransport(Transport):
    def __init__(self, endpoint: str, user: str):
        super().__init__(endpoint)
        self.user = user
        self.host, self.port = endpoint_host_port(endpoint, 22)
        self.control_directory = tempfile.TemporaryDirectory(
            prefix="hdt-", dir="/tmp"
        )
        self.control_path = str(Path(self.control_directory.name) / "control")

    def describe(self) -> dict[str, str]:
        return {
            "transport": "ssh",
            "endpoint": f"{self.host}:{self.port}",
            "user": self.user,
        }

    def ssh_options(self) -> list[str]:
        return [
            "-F",
            "/dev/null",
            "-o",
            "IdentityFile=/dev/null",
            "-o",
            "IdentitiesOnly=yes",
            "-o",
            "PubkeyAuthentication=no",
            "-o",
            "PreferredAuthentications=password,keyboard-interactive",
            "-o",
            "StrictHostKeyChecking=no",
            "-o",
            "UserKnownHostsFile=/dev/null",
            "-o",
            "GlobalKnownHostsFile=/dev/null",
            "-o",
            "ConnectTimeout=8",
            "-o",
            "ControlMaster=auto",
            "-o",
            "ControlPersist=30",
            "-o",
            f"ControlPath={self.control_path}",
        ]

    def ssh_base(self) -> list[str]:
        return [
            "ssh",
            *self.ssh_options(),
            "-p",
            str(self.port),
            f"{self.user}@{self.host}",
        ]

    def agent(self, arguments: Sequence[str], timeout: int = DEFAULT_TIMEOUT) -> Result:
        remote = "sh -s -- " + " ".join(shlex.quote(word) for word in arguments)
        return run_process(
            [*self.ssh_base(), remote],
            stdin=self.probe_program(),
            timeout=timeout,
        )

    def pull(self, source: str, destination: Path) -> Result:
        return run_process(
            [
                "scp",
                *self.ssh_options(),
                "-P",
                str(self.port),
                "-r",
                f"{self.user}@{self.host}:{source}",
                str(destination),
            ],
            timeout=600,
        )

    def close(self) -> None:
        if Path(self.control_path).exists():
            run_process(
                [
                    "ssh",
                    *self.ssh_options(),
                    "-O",
                    "exit",
                    "-p",
                    str(self.port),
                    f"{self.user}@{self.host}",
                ],
                timeout=10,
            )
        self.control_directory.cleanup()


class AdbTransport(Transport):
    def describe(self) -> dict[str, str]:
        return {"transport": "adb", "endpoint": required_endpoint(self.endpoint)}

    def adb_base(self) -> list[str]:
        return ["adb", "-s", required_endpoint(self.endpoint)]

    def agent(self, arguments: Sequence[str], timeout: int = DEFAULT_TIMEOUT) -> Result:
        remote = "sh -s -- " + " ".join(shlex.quote(word) for word in arguments)
        return run_process(
            [*self.adb_base(), "shell", remote],
            stdin=self.probe_program(),
            timeout=timeout,
        )

    def pull(self, source: str, destination: Path) -> Result:
        return run_process(
            [*self.adb_base(), "pull", source, str(destination)], timeout=600
        )


def required_endpoint(endpoint: str | None) -> str:
    if not endpoint:
        raise ValueError("this transport requires --endpoint")
    return endpoint


def copy_path(source: Path, destination: Path) -> None:
    if source.is_dir():
        if destination.exists():
            raise FileExistsError(f"destination already exists: {destination}")
        shutil.copytree(source, destination)
    else:
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, destination)
