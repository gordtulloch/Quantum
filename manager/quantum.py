"""Finding, starting and talking to a Quantum server."""

import collections
import json
import os
import shutil
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
EXE = ".exe" if os.name == "nt" else ""


class ServerError(Exception):
    """A message fit to show the user."""


def config_dir():
    """The same folder the server uses."""
    if os.environ.get("QUANTUM_CONFIG"):
        return Path(os.environ["QUANTUM_CONFIG"])
    if os.name == "nt":
        return Path(os.environ["APPDATA"]) / "Quantum"
    if sys.platform == "darwin":
        return Path.home() / "Library/Application Support/Quantum"
    return Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "Quantum"


def program():
    """QUANTUM_BIN, else the build in this repository, else the search path."""
    given = os.environ.get("QUANTUM_BIN")
    built = HERE.parent / "target" / "release" / f"quantum{EXE}"
    for path in [Path(given)] if given else [built, shutil.which("quantum")]:
        if path and Path(path).is_file():
            return str(Path(path).resolve())
    raise ServerError("The quantum program was not found. Build it, or set QUANTUM_BIN to its path.")


def installed_drivers():
    try:
        result = subprocess.run([program(), "--list-drivers"], capture_output=True, text=True,
                                timeout=20, check=True, creationflags=_no_window())
        return json.loads(result.stdout)
    except (OSError, subprocess.SubprocessError, ValueError) as e:
        raise ServerError(f"Cannot list the drivers: {e}") from e


_drivers = {}


def installed_drivers_cached():
    """Asked of the program again only when it has been rebuilt or replaced."""
    path = program()
    stamp = (path, os.stat(path).st_mtime_ns, os.stat(os.path.dirname(path)).st_mtime_ns)
    if _drivers.get("stamp") != stamp:
        _drivers.update(stamp=stamp, list=installed_drivers())
    return _drivers["list"]


def _no_window():
    return subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0


# The server is on this computer: never go through a proxy.
_opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))


class Server:
    """The server on one INDI port, whether this program started it or not."""

    def __init__(self, port):
        self.port = port
        self.child = None
        self.output = collections.deque(maxlen=40)

    def information(self):
        try:
            return json.loads((config_dir() / f"server-{self.port}.json").read_text("utf-8"))
        except (OSError, ValueError):
            return None

    def call(self, path, method="GET", timeout=10):
        info = self.information()
        if not info:
            raise ServerError("The server is not running.")
        request = urllib.request.Request(
            f"http://127.0.0.1:{int(info['api_port'])}/api/v1{path}", method=method,
            headers={"Authorization": f"Bearer {info['token']}"})
        try:
            with _opener.open(request, timeout=timeout) as reply:
                return json.load(reply)
        except urllib.error.HTTPError as e:
            try:
                message = json.load(e)["error"]
            except (ValueError, KeyError):
                message = f"HTTP {e.code}"
            raise ServerError(message) from e
        except (OSError, ValueError) as e:
            raise ServerError("The server is not answering.") from e

    def status(self):
        """What the server says of itself, or None if it is not running."""
        try:
            return self.call("/status", timeout=3)
        except ServerError:
            return None

    def start(self, drivers, stop_with_page):
        if self.status():
            raise ServerError("The server is already running.")
        command = [program(), "-p", str(self.port)]
        if stop_with_page:
            command.append("--stop-with-parent")
        command += drivers
        self.output.clear()
        options = {}
        if os.name == "nt":
            options["creationflags"] = _no_window() | subprocess.CREATE_NEW_PROCESS_GROUP
        else:
            options["start_new_session"] = True
        try:
            self.child = subprocess.Popen(
                command, stdin=subprocess.PIPE if stop_with_page else subprocess.DEVNULL,
                stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True,
                encoding="utf-8", errors="replace", **options)
        except OSError as e:
            raise ServerError(f"Cannot start the server: {e}") from e
        reader = threading.Thread(target=self._drain, args=(self.child.stderr,), daemon=True)
        reader.start()
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            if self.child.poll() is not None:
                reader.join(2)
                reason = self.output[-1].split("error: ", 1)[-1] if self.output else ""
                raise ServerError(reason or "The server stopped at once.")
            status = self.status()
            if status and status["pid"] == self.child.pid:
                return
            time.sleep(0.1)
        self.child.kill()
        raise ServerError("The server did not answer within 15 seconds.")

    def _drain(self, stream):
        for line in stream:
            self.output.append(line.rstrip())

    def stop(self):
        self.call("/shutdown", "POST")
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            if not self.status():
                if self.child:
                    try:
                        self.child.wait(5)
                    except subprocess.TimeoutExpired:
                        pass
                    self.child = None
                return
            time.sleep(0.2)
        raise ServerError("The server did not stop.")
