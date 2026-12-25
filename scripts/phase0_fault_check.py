"""Phase 0 check: a killed driver is removed and restarted; a killed server leaves no drivers.

Usage: python scripts/phase0_fault_check.py target/release/quantum[.exe]
Starts its own server and only ever kills processes that server started.
"""

import os
import re
import signal
import socket
import subprocess
import sys
import threading
import time

PORT = 17625
log = []


def alive(pid):
    if os.name == "nt":
        out = subprocess.run(["tasklist", "/FI", f"PID eq {pid}", "/NH"], capture_output=True, text=True).stdout
        return str(pid) in out
    try:
        os.kill(pid, 0)
        return True
    except OSError:
        return False


def read_until(sock, buffer, text, timeout=15):
    sock.settimeout(timeout)
    while text not in buffer[0]:
        buffer[0] += sock.recv(65536).decode()


def pids():
    return [int(m) for line in log for m in re.findall(r"started, pid (\d+)", line)]


server = subprocess.Popen([os.path.abspath(sys.argv[1]), "-v", "-p", str(PORT), "indi_simulator_telescope"],
                          stderr=subprocess.PIPE, text=True)
threading.Thread(target=lambda: log.extend(iter(server.stderr.readline, "")), daemon=True).start()
ok = []
try:
    time.sleep(2)
    client = socket.create_connection(("127.0.0.1", PORT), timeout=10)
    buffer = [""]
    client.sendall(b"<getProperties version='1.7'/>")
    read_until(client, buffer, 'name="DRIVER_INFO"')

    os.kill(pids()[-1], signal.SIGTERM)
    buffer[0] = ""
    read_until(client, buffer, "<delProperty")
    ok.append(("killed driver's device is removed", True))
    read_until(client, buffer, 'name="DRIVER_INFO"')
    ok.append(("driver is restarted and its device returns", len(pids()) == 2))

    client.sendall(b"<newSwitchVector device='Telescope Simulator' name='CONNECTION'><oneSwitch name='CONNECT'>On</oneSwitch></newSwitchVector>")
    read_until(client, buffer, 'name="EQUATORIAL_EOD_COORD"')
    client.sendall(b"<newNumberVector device='Telescope Simulator' name='EQUATORIAL_EOD_COORD'><oneNumber name='DEC'>95</oneNumber></newNumberVector>")
    read_until(client, buffer, "outside")
    ok.append(("out-of-range value is refused with a message", True))

    bad = socket.create_connection(("127.0.0.1", PORT), timeout=10)
    bad.sendall(b"<a></b>")
    ok.append(("malformed client is dropped", bad.recv(10) == b""))
    buffer[0] = ""
    client.sendall(b"<pingRequest uid='x'/>")
    read_until(client, buffer, "pingReply")
    ok.append(("other clients are unaffected", True))

    driver = pids()[-1]
    server.kill()
    server.wait()
    time.sleep(2)
    ok.append(("no driver survives a killed server", not alive(driver)))
finally:
    if server.poll() is None:
        server.kill()

for name, passed in ok:
    print(("PASS " if passed else "FAIL ") + name)
sys.exit(0 if ok and all(p for _, p in ok) and len(ok) == 6 else 1)
