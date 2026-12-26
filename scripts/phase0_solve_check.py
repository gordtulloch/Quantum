"""Plate solve rendered frames with ASTAP and compare with where they were pointed (SRS O3).

python scripts/phase0_solve_check.py <frames program> <catalogue> <astap_cli> <star database dir> <work dir>

Build the frames program with: cargo build --release --examples -p quantum-sky

To solve the image saved by phase0_galileo_check.py (needs numpy and astropy, as in Galileo's
Python):

python scripts/phase0_solve_check.py --image <image.npy> <astap_cli> <star database dir>
"""

import math
import os
import subprocess
import sys

if sys.argv[1] == "--image":
    IMAGE, ASTAP, DATABASE = (os.path.abspath(a) for a in sys.argv[2:5])
else:
    FRAMES, CATALOGUE, ASTAP, DATABASE, WORK = (os.path.abspath(a) for a in sys.argv[1:6])
COUNT = 60
RADIUS_DEG = 5  # search radius: a mount's pointing is known roughly

# name, width, height, pixel um, focal length mm, aperture mm, exposure s
CAMERAS = [
    ("main750", 1280, 1024, 5.2, 750, 150, 5),
    ("main500", 1280, 1024, 5.2, 500, 100, 5),
    ("main400", 3008, 3008, 3.76, 400, 62, 5),
    ("colour400", 3008, 3008, 3.76, 400, 62, 5),
    ("guide240", 752, 580, 4.65, 240, 60, 5),
]


def separation(ra1, dec1, ra2, dec2):
    a1, d1, a2, d2 = map(math.radians, (ra1, dec1, ra2, dec2))
    c = math.sin(d1) * math.sin(d2) + math.cos(d1) * math.cos(d2) * math.cos(a2 - a1)
    return math.degrees(math.acos(max(-1.0, min(1.0, c))))


def solve(image, ra, dec, fov):
    # Start the search half a degree away from the truth.
    subprocess.run(
        [ASTAP, "-f", image, "-d", DATABASE, "-fov", f"{fov:.3f}", "-ra", f"{ra / 15:.5f}",
         "-spd", f"{min(180.0, dec + 90.5):.5f}", "-r", str(RADIUS_DEG)],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=120)
    ini = os.path.splitext(image)[0] + ".ini"
    with open(ini) as f:
        values = dict(line.strip().split("=", 1) for line in f if "=" in line)
    if values.get("PLTSOLVD") != "T":
        return None
    return float(values["CRVAL1"]), float(values["CRVAL2"])


def solve_saved_image():
    """The main camera's image against where the mount said it was (equinox of date)."""
    import astropy.units as u
    import numpy as np
    from astropy.coordinates import FK5, SkyCoord
    from astropy.io import fits
    from astropy.time import Time

    with open(IMAGE + ".txt") as f:
        ra, dec = map(float, f.read().split())
    mount = SkyCoord(ra * u.deg, dec * u.deg, frame=FK5(equinox=Time.now()))
    expected = mount.transform_to(FK5(equinox="J2000"))
    path = IMAGE + ".fits"
    fits.PrimaryHDU(np.load(IMAGE).astype(np.uint16)).writeto(path, overwrite=True)
    fov = math.degrees(2 * math.atan(3008 * 3.76 / 1000 / 2 / 400))
    solution = solve(path, expected.ra.deg, expected.dec.deg, fov)
    if solution is None:
        print("FAIL  the image could not be solved")
        return 1
    error = separation(expected.ra.deg, expected.dec.deg, *solution) * 3600
    offset = separation(ra, dec, *solution) * 3600
    print(f"solved: {error:.1f} arcsec from the mount position in J2000 ({offset:.0f} arcsec from it unconverted)")
    return 0 if error < 60 else 1


if sys.argv[1] == "--image":
    sys.exit(solve_saved_image())

for name, width, height, pixel, focal, aperture, seconds in CAMERAS:
    out = os.path.join(WORK, f"{name}-{seconds}s")
    os.makedirs(out, exist_ok=True)
    listing = subprocess.run(
        [FRAMES, CATALOGUE, out] + [str(v) for v in (COUNT, width, height, pixel, focal, aperture, seconds)]
        + (["colour"] if name.startswith("colour") else []),
        capture_output=True, text=True, check=True).stdout.split()
    fov = math.degrees(2 * math.atan(height * pixel / 1000 / 2 / focal))
    errors, failed = [], []
    for line in listing:
        image, ra, dec = line.rsplit(",", 2)
        solution = solve(image, float(ra), float(dec), fov)
        if solution is None:
            failed.append(float(dec))
        else:
            errors.append(separation(float(ra), float(dec), *solution) * 3600)
    errors.sort()
    wide = math.degrees(2 * math.atan(width * pixel / 1000 / 2 / focal))
    print(f"{name}, {wide:.2f} x {fov:.2f} deg, {seconds} s: solved {len(errors)}/{COUNT}", end="")
    if errors:
        print(f", centre error median {errors[len(errors) // 2]:.1f} arcsec, worst {errors[-1]:.1f}", end="")
    if failed:
        print(f", unsolved at dec {', '.join(f'{d:.0f}' for d in failed)}", end="")
    print(flush=True)
