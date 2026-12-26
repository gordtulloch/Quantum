"""Check the ZWO camera and filter wheel drivers through Galileo's INDI adapters: on the bench,
or with no hardware when QUANTUM_ZWO_FAKE=1.

    ..\\Galileo\\.venv\\Scripts\\python.exe -B scripts\\zwo_check.py ..\\Galileo [--cool 10]

It takes short exposures (cover the camera for a meaningful dark level) and turns the filter
wheel. The cooler is left off unless --cool gives a temperature in degrees C.
"""

import argparse
import asyncio
import os
import socket
import subprocess
import sys
import tempfile
import time

parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
parser.add_argument("galileo", help="the Galileo folder")
parser.add_argument("--cool", type=float, help="also cool to this temperature, then warm up")
parser.add_argument("--quantum", default="target/release/quantum.exe")
args = parser.parse_args()
sys.path.insert(0, os.path.abspath(args.galileo))

from galileo.adapters.indi.camera import IndiCameraAdapter
from galileo.adapters.indi.filter_wheel import IndiFWAdapter
from galileo.adapters import indi_client as ic

PORT = 17628
results = []


def check(name, ok, detail=""):
    results.append(bool(ok))
    print(f"{'PASS' if ok else 'FAIL'}  {name}  {detail}", flush=True)


async def wait(predicate, timeout=60.0):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if predicate():
            return True
        await asyncio.sleep(0.2)
    return False


def device(client, prefix):
    return next((d for d in client.get_device_names() if d.startswith(prefix)), None)


async def run():
    with socket.create_connection(("127.0.0.1", PORT), timeout=10) as s:
        s.sendall(b'<getProperties version="1.7"/>')
        seen = ""
        while not ("ZWO CCD" in seen and "ZWO EFW" in seen):
            seen += s.recv(65536).decode("latin-1")
    camera_name = seen[seen.index("ZWO CCD"):].split('"')[0]
    wheel_name = seen[seen.index("ZWO EFW"):].split('"')[0]

    camera = IndiCameraAdapter("localhost", PORT, device_name=camera_name)
    wheel = IndiFWAdapter("localhost", PORT, device_name=wheel_name)
    for adapter in (camera, wheel):
        await adapter.connect()
        check(f"connect {adapter.device_name}", adapter.is_connected)

    info = await camera.get_sensor_info()
    print(f"      sensor: {info}")

    async def shot(seconds, **kwargs):
        started = time.monotonic()
        await camera.start_exposure(seconds, **kwargs)
        image = await camera.get_image_array()
        return image, time.monotonic() - started

    image, took = await shot(1.0, gain=100, offset=20)
    check("full frame", image is not None and image.ndim == 2 and image.size > 1_000_000,
          f"{image.shape}, median {float(__import__('numpy').median(image)):.0f}, {took:.1f} s")
    check("gain and offset are applied", (await camera.read_gain_offset()) == {"gain": 100, "offset": 20},
          str(await camera.read_gain_offset()))
    again, took = await shot(0.01, gain=100, offset=20)
    check("short exposure", again.shape == image.shape, f"{took:.1f} s for the round trip")

    names = wheel.filter_names
    check("filter slots", len(names) >= 5, str(names))
    for slot in (len(names), 1):
        started = time.monotonic()
        await wheel.move_to(slot - 1)  # Galileo counts filters from 0
        arrived = await wait(lambda: (wheel._client.get_state(wheel_name, "FILTER_SLOT") != ic.BUSY
                                      and wheel._client.get_number(wheel_name, "FILTER_SLOT", "FILTER_SLOT_VALUE") == slot), 40)
        check(f"wheel to slot {slot}", arrived, f"{time.monotonic() - started:.1f} s")

    cooling = await camera.read_cooling()
    print(f"      cooling: {cooling}")
    if args.cool is not None:
        await camera.set_temperature(args.cool)
        reached = await wait(lambda: abs(camera.get_temperature() - args.cool) <= 1.0, 600)
        check(f"cool to {args.cool} C", reached, f"{camera.get_temperature():.1f} C at {camera.get_cooler_power():.0f}% power")
        await camera.set_cooler(False)

    for adapter in (camera, wheel):
        await adapter.disconnect()


def main():
    quantum = os.path.abspath(args.quantum)
    with socket.socket() as s:
        if s.connect_ex(("127.0.0.1", PORT)) == 0:
            sys.exit(f"port {PORT} is in use")
    with tempfile.TemporaryDirectory() as folder:
        server = subprocess.Popen(
            [quantum, "-p", str(PORT), "--api-port", "0", "--stop-with-parent", "indi_asi_ccd", "indi_asi_wheel"],
            stdin=subprocess.PIPE, env=dict(os.environ, QUANTUM_CONFIG=folder))
        try:
            for _ in range(100):
                with socket.socket() as s:
                    if s.connect_ex(("127.0.0.1", PORT)) == 0:
                        break
                time.sleep(0.1)
            time.sleep(1.0)
            asyncio.run(asyncio.wait_for(run(), 900))
        finally:
            server.stdin.close()
            try:
                server.wait(10)
            except subprocess.TimeoutExpired:
                server.kill()
    print(f"{sum(results)}/{len(results)} checks passed")
    sys.exit(0 if results and all(results) else 1)


main()
