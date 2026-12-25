"""Phase 0 check: drive a running Quantum server with Galileo's own INDI adapters.

Start the server first:
    target\\release\\quantum -v -p 7624 indi_simulator_telescope indi_simulator_ccd indi_simulator_guide
Then run with Galileo's Python, giving the path to the Galileo checkout:
    ..\\Galileo\\.venv\\Scripts\\python.exe -B scripts\\phase0_galileo_check.py ..\\Galileo [port [image.npy]]

With a third argument, one 5 s image is saved there, with the mount's position beside it, for
phase0_solve_check.py --image.
"""

import asyncio
import sys
import time

sys.path.insert(0, sys.argv[1])
PORT = int(sys.argv[2]) if len(sys.argv) > 2 else 7624

from galileo.adapters import indi_client as ic
from galileo.adapters.indi.camera import IndiCameraAdapter
from galileo.adapters.indi.mount import IndiMountAdapter

results = []


def lit(image):
    """Pixels clearly above the background: star light, far beyond the noise."""
    import numpy as np
    return image > np.median(image) + 200


def check(name, ok, detail=""):
    results.append(ok)
    print(f"{'PASS' if ok else 'FAIL'}  {name}  {detail}")


async def wait(predicate, timeout=60.0):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if predicate():
            return True
        await asyncio.sleep(0.2)
    return False


async def main():
    mount = IndiMountAdapter("localhost", PORT, device_name="Telescope Simulator")
    camera = IndiCameraAdapter("localhost", PORT, device_name="CCD Simulator")
    guide = IndiCameraAdapter("localhost", PORT, device_name="Guide Simulator")
    for adapter in (mount, camera, guide):
        await adapter.connect()
        check(f"connect {adapter.device_name}", adapter.is_connected)
    client = mount._client
    check("camera capabilities", camera.get_capabilities().sensor_width == 3008,
          f"{camera.get_capabilities().sensor_width}x{camera.get_capabilities().sensor_height}")

    radec = lambda e: client.get_number("Telescope Simulator", "EQUATORIAL_EOD_COORD", e)
    settled = lambda: client.get_state("Telescope Simulator", "EQUATORIAL_EOD_COORD") == ic.OK

    async def goto(ra_deg, dec_deg):
        await mount.slew_to_coordinates(ra_deg, dec_deg)
        await asyncio.sleep(0.5)
        arrived = await wait(lambda: settled() and abs(radec("RA") - ra_deg / 15) < 1e-4
                             and abs(radec("DEC") - dec_deg) < 1e-3)
        check(f"slew to RA {ra_deg} Dec {dec_deg}", arrived, f"at {radec('RA'):.4f} h, {radec('DEC'):.3f}")

    async def expose(cam, seconds=1.0):
        started = time.monotonic()
        await cam.start_exposure(seconds)
        image = await cam.get_image_array()
        stars = int(lit(image).sum())
        check(f"image from {cam.device_name}", stars > 0,
              f"{image.shape[1]}x{image.shape[0]}, max {image.max()}, {stars} star pixels, "
              f"{time.monotonic() - started:.1f} s")
        return image

    await goto(83.8, -5.4)
    first = await expose(camera)
    again = await expose(camera)
    same = (lit(first) & lit(again)).sum() / max(lit(first).sum(), 1)
    check("same pointing gives the same stars", same > 0.8, f"{same:.0%} overlap")
    await goto(150.0, 30.0)
    moved = await expose(camera)
    overlap = (lit(first) & lit(moved)).sum() / max(lit(first).sum(), 1)
    check("camera follows the telescope", overlap < 0.2, f"{overlap:.0%} overlap after slewing")
    await expose(guide)
    if len(sys.argv) > 3:
        import numpy as np
        await goto(210.8, 54.35)
        np.save(sys.argv[3], await expose(camera, 5.0))
        with open(sys.argv[3] + ".txt", "w") as f:
            f.write(f"{radec('RA') * 15} {radec('DEC')}")

    await mount.park()
    check("park", await wait(lambda: client.get_switch("Telescope Simulator", "TELESCOPE_PARK", "PARK")
                             and client.get_state("Telescope Simulator", "TELESCOPE_PARK") == ic.OK))
    await mount.unpark()
    check("unpark", client.get_switch("Telescope Simulator", "TELESCOPE_PARK", "UNPARK"))

    for adapter in (guide, camera, mount):
        await adapter.disconnect()
    print(f"\n{sum(results)}/{len(results)} checks passed")
    return 0 if all(results) else 1


sys.exit(asyncio.run(main()))
