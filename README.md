# Quantum

A cross-platform, INDI-compatible device server written in Rust. GPL-3.0-or-later.

**State: in development.** All the version 1 simulators work on Windows: telescope, main and
guide camera, filter wheel, focuser, rotator, dome, weather, GPS and light panel. Drivers for ZWO
ASI cameras and EFW filter wheels are written and pass against a simulated ZWO SDK, but **have not
yet been run on real hardware**. A web page starts and stops the server and chooses drivers. See
[docs](docs/PSD.md).

## Build and run

Star data is not in the repository. Download `ReadMe`, `tyc2.dat.00.gz` to `tyc2.dat.19.gz` and
`suppl_1.dat.gz` from <https://vizier.cfa.harvard.edu/ftp/cats/I/259/> and convert them (once):

```
cargo build --release
target/release/quantum-stars <download directory> target/release/tycho2.qstars
target/release/quantum -v indi_simulator_telescope indi_simulator_ccd indi_simulator_guide
```

The other drivers are `indi_simulator_wheel`, `_focus`, `_rotator`, `_dome`, `_weather`, `_gps`
and `_lightpanel`. They work together: the cameras follow the telescope, focuser, filter wheel,
rotator and light panel, and the dome can follow the telescope. Settings are saved on request
(`CONFIG_PROCESS`) under `%APPDATA%\Quantum`.

The main camera behaves like a colour ASI533MC Pro: images are RGGB Bayer mosaics unless
`SIM_SENSOR` is set to monochrome, or pixels are binned.

Properties beginning `SIM_` control the simulation: tracking errors (`SIM_ERRORS`), best focus
(`SIM_FOCUS`), and the GPS position and fix delay.

Clients connect to `localhost:7624`. The server listens on the local computer only unless
`--bind` says otherwise; INDI has no authentication.

## Web manager

```
python -m venv manager/.venv
manager/.venv/Scripts/pip install -r manager/requirements.txt
manager/.venv/Scripts/python manager/app.py
```

This opens <http://127.0.0.1:8624/>: start and stop the server, pick drivers, see devices and the
log. The server keeps running when the manager is closed unless you tick the option to stop it.
The page is served to this computer only.

## ZWO cameras and filter wheels

```
cargo build --release
python scripts/get_zwo_sdk.py                  # ZWO's two DLLs, placed beside the programs
target/release/quantum -v indi_asi_ccd indi_asi_wheel
```

The camera also needs ZWO's Windows camera driver ("ASI Camera Driver" on ZWO's download page);
the filter wheel needs none. Connect the devices from your INDI client. To check them on the
bench through Galileo's adapters (short exposures, wheel moves; `--cool 10` also tries the
cooler):

```
..\Galileo\.venv\Scripts\python.exe -B scripts\zwo_check.py ..\Galileo
```

Set `QUANTUM_ZWO_FAKE=1` to try the drivers with no hardware. Not yet supported: video
streaming, ST4 guiding, more than one camera or wheel.

## Management API

While the server runs, a JSON API listens on `127.0.0.1`, on the client port plus one (7625;
`--api-port` changes it, 0 turns it off). `server-<port>.json` under `%APPDATA%\Quantum` holds the
port and the token to send as `Authorization: Bearer <token>`.

| Request (under `/api/v1`) | Purpose |
|---|---|
| `GET /health` | Is it there (no token) |
| `GET /status` | Version, process, ports, uptime |
| `GET /drivers`, `GET /drivers/running` | Installed drivers; running ones with state and devices |
| `POST`, `DELETE /drivers/{name}`; `POST /drivers/{name}/restart` | Start, stop, restart |
| `GET /log?after=<n>` | Log lines after number `n` |
| `POST /shutdown` | Stop the server |

## Check

```
cargo test --workspace --release
python scripts/phase0_fault_check.py target/release/quantum.exe
```

`scripts/phase1_simulator_check.py` runs all the simulators together through Galileo's INDI
adapters. `scripts/phase0_galileo_check.py` drives a running server with Galileo's INDI adapters; its
header says how to run it. `scripts/phase0_solve_check.py` plate solves rendered images with
ASTAP. `scripts/manager_check.py` (run with the manager's Python) checks the web manager, API and
ZWO drivers together with the simulated SDK.

## Gaia star data (optional, non-commercial use only)

Tycho-2 is enough for fields about 0.75° × 0.6° and larger. For narrower ones, download fainter
stars from ESA's Gaia DR3 archive for the area you want, then choose Gaia with the camera's
`SIM_CATALOGUE` property:

```
target/release/quantum-gaia --region <ra> <dec> <radius, degrees>
target/release/quantum-gaia                  # whole sky to magnitude 13: large and slow
```

The command shows the licence (CC BY-NC 3.0 IGO) and asks you to confirm non-commercial use.
Each download replaces `%APPDATA%\Quantum\gaia.qstars`; where it has no stars, Tycho-2 is used.
Credit: ESA/Gaia/DPAC.

Star data: Tycho-2 Catalogue (Høg et al. 2000, A&A 355, L27), CDS catalogue I/259.

## Phase 0 results (2026-12-25, Windows 11 x86-64)

| Check (SRS / SDD Section 11) | Result |
|---|---|
| Galileo's INDI mount and camera adapters: connect, slew, expose, park | Passed (14 checks) |
| Killed driver is removed and restarted; killed server leaves no drivers | Passed |
| All simulators together through Galileo's adapters | Passed (31 checks) |
| Linux x86-64, Linux ARM64, macOS | Deferred; Windows is the primary platform |
| KStars, PHD2, CCDciel | Not tested |
| Image through mount, server, camera and Galileo, solved with ASTAP | 0.7 arcsec from the mount position |
| Plate solving at 60 positions, main camera (ASI533 sensor, 400 mm, 1.62° square), mono and colour | 60 and 60 solved |
| Three narrow (750 mm) fields that fail with Tycho-2, using Gaia to magnitude 13 / 14 / 15 | 1 / 2 / 3 solved |
| Same, 240 mm guide camera (0.83° × 0.64°) | 55 solved |
| Same, smaller 1280 × 1024 sensor at 400 / 500 / 750 mm | 57 / 54 / 42 solved |
| Galileo plugin's use of driver XML | Not checked |

## Not yet implemented

- Fields narrower than about 0.75° × 0.6° often lack enough Tycho-2 stars to solve without a
  Gaia download.
- Without `tycho2.qstars` the cameras warn and show an invented sky that cannot be solved.
- Driver profiles, `quantumctl`, control pipe, and the `-f`, `-l`, `-m`, `-d` options.
- Other hardware. The roof, weather station and rain sensor drivers are deferred.
- Some less-used properties of the reference simulators (for example tracking modes, backlash,
  dome speed, image compression). The property sets have not been compared with the reference.
