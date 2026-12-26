"""Check the web manager, the management API and the ZWO drivers together, against the
simulated ZWO SDK. Uses its own ports and settings folder.

    manager/.venv/Scripts/python.exe -B scripts/manager_check.py
"""

import base64
import json
import os
import re
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
INDI, API, WEB = 17630, 17631, 17632
CAMERA, WHEEL = "ZWO CCD ASI183MM Pro (simulated)", "ZWO EFW (simulated)"
results = []
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def check(name, ok, detail=""):
    results.append(bool(ok))
    print(f"{'PASS' if ok else 'FAIL'}  {name}  {detail}", flush=True)


def busy(port):
    with socket.socket() as s:
        return s.connect_ex(("127.0.0.1", port)) == 0


def wait(predicate, timeout=30.0):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        value = predicate()
        if value:
            return value
        time.sleep(0.2)
    return None


def http(url, method="GET", body=None, headers=None):
    request = urllib.request.Request(url, method=method, headers=headers or {},
                                     data=None if body is None else json.dumps(body).encode())
    if body is not None:
        request.add_header("Content-Type", "application/json")
    try:
        with opener.open(request, timeout=40) as reply:
            return reply.status, reply.read().decode()
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode()


class Indi:
    """Just enough of an INDI client."""

    def __init__(self):
        self.socket = socket.create_connection(("127.0.0.1", INDI), timeout=1)
        self.text = ""
        self.send('<getProperties version="1.7"/>')

    def send(self, xml):
        self.socket.sendall(xml.encode())

    def until(self, pattern, timeout=30.0):
        """The first match in what has arrived since the last one."""
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            found = re.search(pattern, self.text, re.S)
            if found:
                self.text = self.text[found.end():]
                return found
            try:
                self.text += self.socket.recv(1 << 20).decode("latin-1")
            except TimeoutError:
                pass
        return None

    def set(self, kind, device, name, **values):
        tag = {"Switch": "oneSwitch", "Number": "oneNumber", "Text": "oneText"}[kind]
        body = "".join(f'<{tag} name="{k}">{v}</{tag}>' for k, v in values.items())
        self.send(f'<new{kind}Vector device="{device}" name="{name}">{body}</new{kind}Vector>')


def vector(kind, device, name, state):
    return rf'<set{kind}Vector device="{re.escape(device)}" name="{name}" state="{state}".*?</set{kind}Vector>'


class Manager:
    def __init__(self, env):
        self.process = subprocess.Popen(
            [sys.executable, "-B", os.path.join(ROOT, "manager", "app.py"), "--port", str(WEB), "--no-browser"],
            env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.base = f"http://127.0.0.1:{WEB}"
        assert wait(lambda: busy(WEB)), "the manager did not start"
        page = http(self.base + "/")[1]
        self.key = re.search(r'name="quantum-key" content="([^"]+)"', page).group(1)

    def call(self, path, body=None):
        status, text = http(self.base + "/api/" + path, "GET" if body is None else "POST", body,
                            {"X-Quantum-Manager": self.key})
        return status, json.loads(text) if text.startswith(("{", "[")) else text

    def state(self):
        return self.call("state")[1]

    def devices(self):
        return {d for r in self.state()["running"] for d in r["devices"]}

    def close(self):
        self.process.kill()
        self.process.wait()


def checks(env, folder, managers):
    def manager():
        managers.append(Manager(env))
        return managers[-1]

    web = manager()
    state = web.state()
    names = {d["name"] for d in state["available"]}
    check("page lists the drivers while the server is stopped",
          state["status"] is None and {"indi_asi_ccd", "indi_asi_wheel", "indi_simulator_ccd"} <= names,
          f"{len(names)} drivers")
    check("page refuses requests without its key", http(web.base + "/api/state")[0] == 403
          and http(web.base + "/api/server/start", "POST", {})[0] == 403)
    check("page refuses a foreign host name", http(web.base + "/", headers={"Host": "evil.example"})[0] == 403)

    web.call("settings", {"port": INDI})
    web.call("drivers", {"drivers": ["indi_asi_ccd"]})
    status, reply = web.call("server/start", {})
    state = web.state()
    check("start the server from the page", status == 200 and state["status"]["indi_port"] == INDI, str(reply))
    check("camera driver runs and names its device", wait(lambda: CAMERA in web.devices()), str(web.devices()))
    web.call("drivers", {"drivers": ["indi_asi_ccd", "indi_asi_wheel"]})
    check("adding a driver starts it", wait(lambda: WHEEL in web.devices()))

    api = f"http://127.0.0.1:{API}/api/v1"
    check("API health needs no token", http(api + "/health")[0] == 200)
    check("API refuses a missing or wrong token", http(api + "/status")[0] == 401
          and http(api + "/shutdown", "POST", headers={"Authorization": "Bearer wrong"})[0] == 401)
    with open(os.path.join(folder, f"server-{INDI}.json")) as f:
        token = {"Authorization": f"Bearer {json.load(f)['token']}"}
    check("API reports an unknown driver", http(api + "/drivers/indi_nothing", "POST", headers=token)[0] == 404)
    check("API refuses to start a driver twice", http(api + "/drivers/indi_asi_ccd", "POST", headers=token)[0] == 409)

    client = Indi()
    client.set("Switch", CAMERA, "CONNECTION", CONNECT="On")
    client.set("Switch", WHEEL, "CONNECTION", CONNECT="On")
    check("camera connects", client.until(rf'<defBLOBVector device="{re.escape(CAMERA)}"'))
    client.send(f'<enableBLOB device="{CAMERA}">Also</enableBLOB>')
    client.set("Number", CAMERA, "CCD_TEMPERATURE", CCD_TEMPERATURE_VALUE=17)
    check("cooler reaches the target", client.until(vector("Number", CAMERA, "CCD_TEMPERATURE", "Ok")))
    client.set("Number", CAMERA, "CCD_CONTROLS", Gain=200)
    client.set("Number", CAMERA, "CCD_BINNING", HOR_BIN=2, VER_BIN=2)
    client.set("Number", CAMERA, "CCD_EXPOSURE", CCD_EXPOSURE_VALUE=1)
    image = client.until(r'<setBLOBVector.*?<oneBLOB[^>]*format="\.fits"[^>]*>(.*?)</oneBLOB>', 60)
    fits = base64.b64decode(image.group(1)) if image else b""
    header = fits[:2880].decode("latin-1")
    card = lambda key: (re.search(rf"{key}\s*=\s*('[^']*'|[^ /]+)", header) or [None, None])[1]
    check("binned image arrives with its header",
          (card("NAXIS1"), card("NAXIS2"), card("GAIN"), card("XBINNING")) == ("2744", "1836", "200", "2"),
          f"{card('NAXIS1')}x{card('NAXIS2')} gain {card('GAIN')}")
    client.set("Number", WHEEL, "FILTER_SLOT", FILTER_SLOT_VALUE=4)
    moved = client.until(vector("Number", WHEEL, "FILTER_SLOT", "Ok"))
    check("filter wheel moves", moved and re.search(r">\s*4\s*<", moved.group(0)))

    web.call("drivers", {"drivers": ["indi_asi_ccd"]})
    check("removing a driver stops it and removes its device",
          client.until(rf'<delProperty device="{re.escape(WHEEL)}"') and WHEEL not in web.devices())
    web.call("drivers/indi_asi_ccd/restart", {})
    check("a driver restarts", wait(lambda: CAMERA in web.devices()))
    client.socket.close()

    pid = web.state()["status"]["pid"]
    web.close()
    time.sleep(1)
    web = manager()
    state = web.state()
    check("server outlives the manager and is found again", state["status"] and state["status"]["pid"] == pid)
    check("the selection is remembered", state["settings"]["drivers"] == ["indi_asi_ccd"])
    web.call("server/stop", {})
    check("stop the server from the page", web.state()["status"] is None and wait(lambda: not busy(INDI), 5))
    check("its information file is removed", not os.path.exists(os.path.join(folder, f"server-{INDI}.json")))

    web.call("settings", {"stop_with_page": True, "auto_start": True})
    web.close()
    web = manager()
    check("auto-start", wait(lambda: web.state()["status"]))
    web.call("settings", {"auto_start": False})
    web.close()
    check("tied server stops with the manager", wait(lambda: not busy(INDI) and not busy(API), 15))

    web = manager()
    with socket.socket() as taken:
        taken.bind(("127.0.0.1", 0))
        taken.listen()
        web.call("settings", {"port": taken.getsockname()[1]})
        status, reply = web.call("server/start", {})
        check("a port in use is explained", status == 409 and "cannot listen" in reply.get("error", ""), str(reply))


def main():
    for port in (INDI, API, WEB):
        if busy(port):
            sys.exit(f"port {port} is in use; close whatever holds it first")
    managers = []
    with tempfile.TemporaryDirectory() as folder:
        env = dict(os.environ, QUANTUM_CONFIG=folder, QUANTUM_ZWO_FAKE="1", PYTHONDONTWRITEBYTECODE="1")
        try:
            checks(env, folder, managers)
        finally:
            # The last server is tied to its manager; a detached one is asked to leave.
            for m in managers:
                m.close()
            try:
                with open(os.path.join(folder, f"server-{INDI}.json")) as f:
                    token = json.load(f)["token"]
                http(f"http://127.0.0.1:{API}/api/v1/shutdown", "POST", {}, {"Authorization": f"Bearer {token}"})
            except OSError:
                pass
    print(f"{sum(results)}/{len(results)} checks passed")
    sys.exit(0 if results and all(results) else 1)


main()
