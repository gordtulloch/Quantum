"""Run every simulator together and check them through Galileo's INDI adapters.

Starts its own server, with its own settings folder, so nothing of the user's is touched.
Run with Galileo's Python from the Quantum folder, after `cargo build --release` and with the
star catalogue beside the programs:

    ..\\Galileo\\.venv\\Scripts\\python.exe -B scripts\\phase1_simulator_check.py ..\\Galileo

Set QUANTUM_GAIA to a downloaded Gaia file to check that the camera uses it.
"""

import asyncio
import os
import socket
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.abspath(sys.argv[1]))
PORT = 17626
QUANTUM = os.path.abspath(sys.argv[2] if len(sys.argv) > 2 else "target/release/quantum.exe")
DRIVERS = ["indi_simulator_" + n for n in
           ("telescope", "ccd", "guide", "wheel", "focus", "rotator", "dome", "weather", "gps", "lightpanel")]

import numpy as np

from galileo.adapters import indi_client as ic
from galileo.adapters.indi.camera import IndiCameraAdapter
from galileo.adapters.indi.dome import IndiDomeAdapter
from galileo.adapters.indi.filter_wheel import IndiFWAdapter
from galileo.adapters.indi.flat_panel import IndiFlatPanelAdapter
from galileo.adapters.indi.focuser import IndiFocuserAdapter
from galileo.adapters.indi.mount import IndiMountAdapter
from galileo.adapters.indi.rotator import IndiRotatorAdapter
from galileo.adapters.indi.weather import IndiWeatherAdapter

SCOPE, CCD, GUIDE = "Telescope Simulator", "CCD Simulator", "Guide Simulator"
results = []


def check(name, ok, detail=""):
    results.append(bool(ok))
    print(f"{'PASS' if ok else 'FAIL'}  {name}  {detail}", flush=True)


async def wait(predicate, timeout=60.0):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if predicate():
            return True
        await asyncio.sleep(0.1)
    return False


def shift(before, after):
    """How far the stars moved between two images, in pixels (down, right)."""
    a, b = (np.fft.rfft2((i > np.median(i) + 200).astype(float)) for i in (before, after))
    peak = np.fft.irfft2(b * np.conj(a), s=before.shape)
    at = np.unravel_index(np.argmax(peak), peak.shape)
    return tuple(int(v - s if v > s // 2 else v) for v, s in zip(at, before.shape))


def overlap(a, b):
    a, b = (i > np.median(i) + 200 for i in (a, b))
    return float((a & b).sum() / max(a.sum(), 1))


def a_star(image):
    """Centre of a bright star that is not saturated, away from the edges."""
    inner = image[50:-50, 50:-50]
    candidates = np.argwhere((inner > 10000) & (inner < 40000))
    candidates = sorted(candidates, key=lambda c: -int(inner[tuple(c)]))
    for y, x in candidates:
        y, x = int(y) + 50, int(x) + 50
        if image[y, x] == image[y - 8:y + 9, x - 8:x + 9].max():
            return y, x
    raise AssertionError("no unsaturated star in the image")


def peak(image, star):
    """Height above the sky of the star found at *star*."""
    y, x = star
    return float(image[y - 8:y + 9, x - 8:x + 9].max()) - float(np.median(image))


async def run():
    mount = IndiMountAdapter("localhost", PORT, device_name=SCOPE)
    camera = IndiCameraAdapter("localhost", PORT, device_name=CCD)
    guide = IndiCameraAdapter("localhost", PORT, device_name=GUIDE)
    wheel = IndiFWAdapter("localhost", PORT, device_name="Filter Simulator")
    focuser = IndiFocuserAdapter("localhost", PORT, device_name="Focuser Simulator")
    rotator = IndiRotatorAdapter("localhost", PORT, device_name="Rotator Simulator")
    dome = IndiDomeAdapter("localhost", PORT, device_name="Dome Simulator")
    weather = IndiWeatherAdapter("localhost", PORT, device_name="Weather Simulator")
    panel = IndiFlatPanelAdapter("localhost", PORT, device_name="Light Panel Simulator")
    adapters = (mount, camera, guide, wheel, focuser, rotator, dome, weather, panel)
    for adapter in adapters:
        await adapter.connect()
        check(f"connect {adapter.device_name}", adapter.is_connected)
    client = mount._client
    number = client.get_number
    state = client.get_state

    async def settle(device, prop, timeout=60.0):
        await asyncio.sleep(0.5)
        return await wait(lambda: state(device, prop) != ic.BUSY, timeout)

    async def shot(cam, seconds=2.0, kind="Light"):
        await cam.start_exposure(seconds, frame_type=kind)
        return await cam.get_image_array()

    # Perfect tracking while images are compared.
    client.send_number(SCOPE, "SIM_ERRORS", {"PE_ARCSEC": 0, "DRIFT_RA": 0, "DRIFT_DEC": 0})
    await mount.slew_to_coordinates(84.0, -5.0)
    await asyncio.sleep(0.5)
    await settle(SCOPE, "EQUATORIAL_EOD_COORD")
    await wheel.move_to(7)  # Luminance
    base = await shot(camera)

    check("filter names", wheel.filter_names[:4] == ["Red", "Green", "Blue", "H_Alpha"], str(wheel.filter_names))
    await wheel.move_to(3)
    narrow = await shot(camera)
    ratio = (narrow.astype(float) - 1000).sum() / (base.astype(float) - 1000).sum()
    check("H-alpha filter dims the image", ratio < 0.2, f"{ratio:.2f} of luminance")
    await wheel.move_to(7)

    star = a_star(base)
    await focuser.move_to(45000)
    soft = await shot(camera)
    check("defocus softens stars", peak(soft, star) < 0.3 * peak(base, star),
          f"peak {peak(soft, star):.0f} against {peak(base, star):.0f}")
    await focuser.move_to(50000)
    again = await shot(camera)
    check("refocus restores them", peak(again, star) > 0.9 * peak(base, star), f"peak {peak(again, star):.0f}")

    await rotator.move_to_angle(180.0)
    await settle("Rotator Simulator", "ABS_ROTATOR_ANGLE")
    turned = await shot(camera)
    check("rotator turns the field", overlap(base, turned[::-1, ::-1]) > 0.7 and overlap(base, turned) < 0.3,
          f"{overlap(base, turned[::-1, ::-1]):.0%} match when turned back")
    await rotator.move_to_angle(0.0)
    await settle("Rotator Simulator", "ABS_ROTATOR_ANGLE")

    # 4 s at half sidereal is 30 arcsec, 15.5 pixels at 1.94 arcsec per pixel.
    client.send_number(SCOPE, "TELESCOPE_TIMED_GUIDE_NS", {"TIMED_GUIDE_N": 4000, "TIMED_GUIDE_S": 0})
    await asyncio.sleep(4.8)
    pulsed = await shot(camera)
    down, right = shift(base, pulsed)
    check("mount guide pulse moves the image", 14 <= abs(down) <= 17 and abs(right) <= 1, f"{down}, {right} px")
    client.send_number(GUIDE, "TELESCOPE_TIMED_GUIDE_NS", {"TIMED_GUIDE_N": 0, "TIMED_GUIDE_S": 4000})
    await asyncio.sleep(4.8)
    back = await shot(camera)
    down, right = shift(base, back)
    check("guide camera port moves it back", abs(down) <= 1 and abs(right) <= 1, f"{down}, {right} px")

    client.send_number(SCOPE, "SIM_ERRORS", {"DRIFT_DEC": 2.0})
    await asyncio.sleep(10)
    drifted = await shot(camera)
    down, right = shift(back, drifted)
    check("tracking drift moves the image", 8 <= abs(down) <= 16, f"{down} px after about 12 s at 2 arcsec/s")
    client.send_number(SCOPE, "SIM_ERRORS", {"DRIFT_DEC": 0})

    await panel.set_brightness(128)
    await panel.light_on()
    await asyncio.sleep(0.5)
    flat = await shot(camera, 1.0, "Flat")
    centre, corner = np.median(flat[1400:1600, 1400:1600]), np.median(flat[:100, :100])
    check("light panel gives a vignetted flat", 15000 < centre < 25000 and corner < 0.85 * centre,
          f"centre {centre:.0f}, corner {corner:.0f}")
    def planes(image):
        """Median of the red, green and blue pixels of an RGGB array, above the bias."""
        middle = image[1000:2000, 1000:2000].astype(float) - 1000
        return (np.median(middle[::2, ::2]), np.median(middle[::2, 1::2]), np.median(middle[1::2, 1::2]))

    red, green, blue = planes(flat)
    header = client.latest_blob(CCD, "CCD1")[0][:2880]
    check("colour sensor gives a Bayer image", b"BAYERPAT= 'RGGB" in header and red < 0.75 * green and blue < 0.85 * green
          and client.get_text(CCD, "CCD_CFA", "CFA_TYPE") == "RGGB", f"R {red:.0f} G {green:.0f} B {blue:.0f}")
    client.send_switch(CCD, "SIM_SENSOR", {"SENSOR_MONO": True, "SENSOR_COLOUR": False})
    await asyncio.sleep(0.5)
    mono = await shot(camera, 1.0, "Flat")
    red, green, blue = planes(mono)
    check("monochrome mode has no array", abs(red / green - 1) < 0.02 and abs(blue / green - 1) < 0.02
          and b"BAYERPAT" not in client.latest_blob(CCD, "CCD1")[0][:2880]
          and client.get_property(CCD, "CCD_CFA") is None, f"R {red:.0f} G {green:.0f} B {blue:.0f}")
    client.send_switch(CCD, "SIM_SENSOR", {"SENSOR_COLOUR": True, "SENSOR_MONO": False})
    await panel.light_off()
    await asyncio.sleep(0.5)
    dark = await shot(camera, 2.0, "Dark")
    check("dark frame is dark", dark.max() < 1200, f"max {dark.max()}")

    client.send_number(CCD, "CCD_TEMPERATURE", {"CCD_TEMPERATURE_VALUE": 10.0})
    await asyncio.sleep(1)
    cooling = state(CCD, "CCD_TEMPERATURE") == ic.BUSY
    await wait(lambda: state(CCD, "CCD_TEMPERATURE") == ic.OK, 30)
    check("cooling takes time and arrives", cooling and number(CCD, "CCD_TEMPERATURE", "CCD_TEMPERATURE_VALUE") == 10.0,
          f"power {number(CCD, 'CCD_COOLER_POWER', 'CCD_COOLER_VALUE'):.0f}%")

    await dome.open_shutter()
    check("shutter opens", await settle("Dome Simulator", "DOME_SHUTTER")
          and client.get_switch("Dome Simulator", "DOME_SHUTTER", "SHUTTER_OPEN"))
    await dome.slew_to_azimuth(120.0)
    await settle("Dome Simulator", "ABS_DOME_POSITION")
    check("dome turns", abs(number("Dome Simulator", "ABS_DOME_POSITION", "DOME_ABSOLUTE_POSITION") - 120) < 0.1)
    client.send_switch("Dome Simulator", "DOME_AUTOSYNC", {"DOME_AUTOSYNC_ENABLE": True, "DOME_AUTOSYNC_DISABLE": False})
    await asyncio.sleep(1)
    await settle("Dome Simulator", "ABS_DOME_POSITION")
    azimuth = number("Dome Simulator", "ABS_DOME_POSITION", "DOME_ABSOLUTE_POSITION")
    check("dome follows the telescope", abs(azimuth - 120) > 1, f"moved to {azimuth:.1f}")
    client.send_switch("Dome Simulator", "DOME_AUTOSYNC", {"DOME_AUTOSYNC_ENABLE": False, "DOME_AUTOSYNC_DISABLE": True})
    await dome.park()
    check("dome parks", await wait(lambda: client.get_switch("Dome Simulator", "DOME_PARK", "PARK")
                                   and state("Dome Simulator", "DOME_PARK") == ic.OK))
    await dome.unpark()

    await weather.poll()
    check("weather starts safe", weather.is_safe and weather.temperature == 15.0, f"{weather.temperature} C")
    client.send_number("Weather Simulator", "WEATHER_CONTROL", {"Precip": 2})
    await wait(lambda: state("Weather Simulator", "WEATHER_STATUS") == ic.ALERT, 5)
    await weather.poll()
    check("rain makes it unsafe", not weather.is_safe)

    client.send_switch("GPS Simulator", "CONNECTION", {"CONNECT": True, "DISCONNECT": False})
    fixed = await wait(lambda: state("GPS Simulator", "GEOGRAPHIC_COORD") == ic.OK, 15)
    check("GPS gets a fix", fixed and number("GPS Simulator", "GEOGRAPHIC_COORD", "LAT") > 51,
          client.get_text("GPS Simulator", "TIME_UTC", "UTC"))

    client.send_switch(CCD, "SIM_CATALOGUE", {"CATALOGUE_GAIA": True, "CATALOGUE_TYCHO": False})
    await asyncio.sleep(2)
    if os.path.exists(os.environ.get("QUANTUM_GAIA", "")):
        await shot(camera)
        header = client.latest_blob(CCD, "CCD1")[0][:5760]
        check("camera uses the Gaia download", b"Gaia DR3" in header
              and "CC BY-NC" in (client.last_message(CCD) or ""))
    else:
        check("choosing Gaia without a download is refused", state(CCD, "SIM_CATALOGUE") == ic.ALERT
              and client.get_switch(CCD, "SIM_CATALOGUE", "CATALOGUE_TYCHO"), client.last_message(CCD) or "")

    # Saved settings come back after reconnecting.
    device = "Focuser Simulator"
    client.send_number(device, "FOCUS_MAX", {"FOCUS_MAX_VALUE": 80000})
    await asyncio.sleep(0.3)
    client.send_switch(device, "CONFIG_PROCESS", {"CONFIG_SAVE": True})
    await asyncio.sleep(0.5)
    client.send_switch(device, "CONNECTION", {"CONNECT": False, "DISCONNECT": True})
    await wait(lambda: client.get_property(device, "FOCUS_MAX") is None, 5)
    client.send_switch(device, "CONNECTION", {"CONNECT": True, "DISCONNECT": False})
    await wait(lambda: number(device, "FOCUS_MAX", "FOCUS_MAX_VALUE") == 80000, 5)
    check("saved settings are restored", number(device, "FOCUS_MAX", "FOCUS_MAX_VALUE") == 80000)

    for adapter in reversed(adapters):
        await adapter.disconnect()


def main():
    with socket.socket() as probe:
        if probe.connect_ex(("127.0.0.1", PORT)) == 0:
            sys.exit(f"port {PORT} is already in use; stop the server holding it first")
    with tempfile.TemporaryDirectory() as settings:
        server = subprocess.Popen([QUANTUM, "-p", str(PORT)] + DRIVERS,
                                  env=dict(os.environ, QUANTUM_CONFIG=settings,
                                           QUANTUM_GAIA=os.environ.get("QUANTUM_GAIA", os.path.join(settings, "none"))),
                                  stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            time.sleep(3)
            asyncio.run(asyncio.wait_for(run(), 600))
        finally:
            server.terminate()
            server.wait(10)
    print(f"\n{sum(results)}/{len(results)} checks passed")
    return 0 if all(results) else 1


sys.exit(main())
