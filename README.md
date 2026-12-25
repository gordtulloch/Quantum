# Quantum

A cross-platform, INDI-compatible device server written in Rust. GPL-3.0-or-later.

**State: in development.** All the version 1 simulators work on Windows: telescope, main and
guide camera, filter wheel, focuser, rotator, dome, weather, GPS and light panel. Hardware
drivers are not started. See [docs](docs/PSD.md).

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

Properties beginning `SIM_` control the simulation: tracking errors (`SIM_ERRORS`), best focus
(`SIM_FOCUS`), and the GPS position and fix delay.

Clients connect to `localhost:7624`. The server listens on the local computer only unless
`--bind` says otherwise; INDI has no authentication.

## Check

```
cargo test --workspace --release
python scripts/phase0_fault_check.py target/release/quantum.exe
```

`scripts/phase1_simulator_check.py` runs all the simulators together through Galileo's INDI
adapters. `scripts/phase0_galileo_check.py` drives a running server with Galileo's INDI adapters; its
header says how to run it. `scripts/phase0_solve_check.py` plate solves rendered images with
ASTAP.

Star data: Tycho-2 Catalogue (Høg et al. 2000, A&A 355, L27), CDS catalogue I/259.

## Phase 0 results (2026-12-25, Windows 11 x86-64)

| Check (SRS / SDD Section 11) | Result |
|---|---|
| Galileo's INDI mount and camera adapters: connect, slew, expose, park | Passed (14 checks) |
| Killed driver is removed and restarted; killed server leaves no drivers | Passed |
| All simulators together through Galileo's adapters | Passed (28 checks) |
| Linux x86-64, Linux ARM64, macOS | Deferred; Windows is the primary platform |
| KStars, PHD2, CCDciel | Not tested |
| Image through mount, server, camera and Galileo, solved with ASTAP | 0.7 arcsec from the mount position |
| Plate solving at 60 positions, main camera (ASI533 sensor, 400 mm, 1.62° square) | 60 solved |
| Same, 240 mm guide camera (0.83° × 0.64°) | 55 solved |
| Same, smaller 1280 × 1024 sensor at 400 / 500 / 750 mm | 57 / 54 / 42 solved |
| Galileo plugin's use of driver XML | Not checked |

## Not yet implemented

- Fields narrower than about 0.75° × 0.6° often lack enough Tycho-2 stars to solve; the Gaia
  option that addresses this is not built.
- Without `tycho2.qstars` the cameras warn and show an invented sky that cannot be solved.
- REST API, `quantumctl`, control pipe, and the `-f`, `-l`, `-m`, `-d` options.
- The hardware drivers (roll-off roof, weather station, rain sensor).
- Gaia star data; a colour (Bayer) camera mode.
- Some less-used properties of the reference simulators (for example tracking modes, backlash,
  dome speed, image compression). The property sets have not been compared with the reference.
