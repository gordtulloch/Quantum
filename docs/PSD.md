# Quantum — PSD (Project Scope Document)

| | |
|---|---|
| **Project** | Quantum — a new, cross-platform, INDI-compatible device server written in Rust |
| **Document** | PSD (Project Scope Document), v1.0 |
| **Status** | Scope agreed |
| **Date** | 2026-12-25 |
| **Licence** | GPL-3.0 |
| **Downstream documents** | SRS (Software Requirements Specification), SDD (Software Design Description), RTM (Requirements Traceability Matrix) |

---

## 1. Purpose of This Document

This document defines the scope of Quantum: what it will and will not do, what it targets, the requirement domains that the SRS will decompose, and the main issues and challenges. Each domain carries an ID prefix so that requirements, design components and the RTM can trace back here.

## 2. Background and Motivation

[INDI](https://indilib.org/) is a widely used open protocol and driver framework for astronomical devices: a server (`indiserver`) runs device drivers and connects them to clients. INDI was designed around Unix. Its client library builds natively on Windows, but its server and drivers do not; the [official Windows route](https://indilib.org/tutorials/indi-on-windows.html) is Linux under WSL2.

Quantum is a **new implementation**, not a port. It keeps compatibility with INDI **clients**, and is free to design everything behind the server afresh. It uses no INDIGO code and does not depend on or contribute to the current INDI codebase at run time.

**Primary intent.** Quantum is the Windows version of INDI that Galileo's [INDI Server plugin](../../Galileo/docs/plugins/indi_server/PSD.md) installs and runs. That plugin downloads, installs and supervises a local `indiserver` on Linux and macOS, and declares Windows unsupported (its non-goal N1). Quantum fills that gap: a Windows user installs the same plugin and gets an INDI server on `localhost`. Quantum must also run **standalone, in place of `indiserver`**, with any INDI client and without Galileo installed.

## 3. Vision Statement

> A Galileo user on Windows installs the INDI Server plugin, picks their devices and presses Start, with no Linux or virtual machine. Behind it is a clean, modern device server that runs natively on Windows, Linux (x86-64 and ARM64) and macOS, that existing INDI clients can use unchanged, and for which drivers are simple to write.

## 4. Goals and Objectives

| # | Goal |
|---|---|
| G0 | **Primary:** provide INDI on Windows, installed and managed through Galileo's INDI Server plugin |
| G1 | A new server and driver framework written in Rust |
| G2 | Native on Windows, Linux x86-64, Linux ARM64 and macOS from one codebase |
| G3 | Existing INDI clients connect and work unchanged |
| G4 | A modern JSON interface between server and drivers, independent of INDI's XML |
| G5 | Version 1 provides the common INDI simulators, with main camera and guide camera combined into one camera simulator |
| G6 | Writing a driver requires only the driver framework, with no knowledge of the INDI protocol |
| G7 | A crashed driver does not take down the server or other drivers |
| G8 | Run standalone as a drop-in replacement for `indiserver`, with no dependence on Galileo |
| G9 | Version 1 operates real observatory safety equipment: the roll-off roof, weather station and rain sensor (Section 8.2) |

## 5. Non-Goals (Explicitly Out of Scope)

- **No running existing INDI drivers.** They use the XML driver interface and INDI's C++ library. A remote `indiserver` can still be chained (Section 8, `CHAIN`).
- **No source or API compatibility** with `libindi`.
- **No INDIGO support.**
- **No other hardware drivers in version 1** (no mounts, cameras or focusers) beyond the three in Section 8.2.
- **No spectrograph, sky quality meter, input/output, alignment correction or dust cover simulators** in version 1. The radio receiver simulator is also left out.
- **No separate guide-camera simulator** (Section 8.1).
- **No client application.** KStars, Galileo and others fill that role.
- **No Unix shared-memory image transfer to clients** in version 1; images go over TCP.

## 6. Architecture Overview

```
INDI clients                    Quantum server                    Drivers (one process each)
(KStars, PHD2,   INDI XML  +--------------------+     JSON     +---------------------+
 CCDciel,       <--------> | INDI front end     |              | Telescope simulator |
 Galileo)         TCP      | Device/property    | <----------> | Camera simulator    |
                           |   model and router |  WebSocket   | Focuser simulator   |
Remote indiserver <------> | Driver supervisor  |              | ...                 |
                           +--------------------+              +---------------------+
                                 ^ REST: management (start, stop, status, logs)
```

- **XML stays at one edge.** Clients speak it, so the server must. Nothing behind the front end depends on it.
- **The device model is protocol-neutral,** so another front end (Alpaca, for example) could be added later without changing drivers.

### 6.1 Server-to-driver interface

The traffic is mostly events: a driver reports a slewing mount's position, a temperature reading or a finished image without being asked. Plain REST is request/response, so the server would have to poll or each side would have to run an HTTP server. It also adds HTTP overhead to every message.

Quantum therefore uses:

| Need | Mechanism |
|---|---|
| Device messages, both directions | JSON messages over one persistent WebSocket per driver |
| Images and other binary data | Binary WebSocket frames with a small JSON header, never Base64 inside JSON |
| Management (start/stop drivers, status, logs) | REST API on the server |

The server starts each driver process, which connects back over localhost with a one-time token. The message format is versioned and documented, so drivers could later be written in other languages or run on another machine.

### 6.2 Standalone use

A user or script that starts `indiserver` today should be able to start Quantum instead:

```
quantum -v -p 7624 indi_simulator_telescope indi_simulator_ccd
```

| `indiserver` behaviour | Quantum |
|---|---|
| Common options (`-p`, `-v`, `-f`) | Accepted with the same meaning; the full list to support is set in the SRS |
| Drivers named on the command line | The same names are accepted for the drivers Quantum provides |
| `start` / `stop` lines on a control FIFO | Supported: a FIFO on Linux and macOS, a named pipe on Windows |
| Stops its drivers when it stops | Same |

The limit on "drop-in" is drivers: Quantum runs only its own, so it replaces `indiserver` where the drivers needed have been written for it.

### 6.3 Galileo plugin integration

Galileo's core already reaches INDI through its own client on `localhost:7624`, so **core needs no change**. The work is in the plugin and in how Quantum is packaged.

| Plugin behaviour today (Linux and macOS) | What Quantum and the plugin need on Windows |
|---|---|
| Downloads a package listed in a signed index on the project website | A Windows x86-64 package in new `win_x64` slots, with the same signature and SHA-256 checks |
| Installs in the user's folder, then one `sudo` step for system parts | A per-user install with no administrator rights for version 1; hardware drivers may later need a separate, visible step |
| Starts the server with a port, and adopts one already running | Quantum accepts the same port and verbose options, and can be detected the same way |
| Builds its driver list from INDI's driver description XML | Quantum ships description files in the same format |
| Adds and removes drivers through a FIFO (`-f`) | Windows has no equivalent FIFO: the plugin uses Quantum's REST API |
| Restarts a crashed server, captures its log, stops it cleanly | The same, plus no driver processes left behind |

The simulators keep INDI's device names (for example `CCD Simulator` and `Guide Simulator`), so existing Galileo settings and test scripts work.

The plugin's own PSD, SRS, SDD and RTM need revising to add Windows. On Linux and macOS the plugin keeps installing upstream INDI, which has far more drivers.

## 7. Target Platforms and Distribution

All four are built natively, with no emulation or compatibility layer. **Windows comes first:** it is the platform the plugin needs Quantum on.

| Platform | Requirement | Distribution |
|---|---|---|
| Windows | Windows 10/11, x86-64 | Standalone installer; the same package is installed by Galileo's plugin |
| Linux x86-64 | Current mainstream distributions | Package or archive |
| Linux ARM | ARM64, including Raspberry Pi 5 | Package or archive |
| macOS | Apple Silicon and Intel | Signed, notarized installer |

Every change is built and tested on all four. macOS signing and notarization need a paid Apple Developer account.

## 8. Functional Requirement Domains (Scope-Level)

| ID Prefix | Domain | Scope Description | Priority |
|---|---|---|---|
| `INDI` | Client Front End | INDI protocol over TCP (default port 7624): property definition and updates, client commands, messages, device removal, image (BLOB) delivery and BLOB enable/disable | MVP |
| `MODEL` | Device Model | Protocol-neutral devices, properties, states and permissions; INDI standard property names and device-interface types | MVP |
| `LINK` | Driver Interface | The JSON/WebSocket protocol of Section 6.1, versioned and documented | MVP |
| `SUP` | Driver Supervisor | Start, stop, restart, health check, clean shutdown; no orphaned processes | MVP |
| `SNOOP` | Driver-to-Driver Data | A driver subscribes to another device's properties through the server (the camera follows the mount) | MVP |
| `SDK` | Driver Framework | Rust library for writing drivers: device-type templates, serial and TCP connections, configuration persistence, logging | MVP |
| `SIM` | Simulators | Section 8.1 | MVP |
| `MGMT` | Management | REST API and command-line tool; driver profiles | MVP |
| `CLI` | Standalone Server | Section 6.2: `indiserver`-compatible command line, driver names and control pipe | MVP |
| `GAL` | Galileo Integration | Section 6.3: Windows package, signed index entry, driver description files, plugin control interface | MVP |
| `UI` | Server Manager | Standalone graphical or web front end to `MGMT` | Later |
| `CHAIN` | Server Chaining | Connect to a remote `indiserver` or Quantum server and expose its devices | Phase 2 |
| `HW` | Hardware Drivers | Roof, weather station and rain sensor (Section 8.2); USB, vendor-camera and further drivers later | MVP (the three); Phase 2 onward (others) |

### 8.1 Version 1 Simulators

| Simulator | INDI equivalent |
|---|---|
| Telescope | `indi_simulator_telescope` |
| **Camera** (main and guide) | `indi_simulator_ccd` and `indi_simulator_guide` |
| Filter wheel | `indi_simulator_wheel` |
| Focuser | `indi_simulator_focus` |
| Rotator | `indi_simulator_rotator` |
| Dome | `indi_simulator_dome` |
| Weather station | `indi_simulator_weather` |
| GPS | `indi_simulator_gps` |
| Light panel | `indi_simulator_lightpanel` |

**Combined camera simulator.** One driver program with a camera that can guide: it accepts guide pulses and produces guide frames. A normal session needs a main and a guide camera at the same time, so the driver can be started as two devices with separate sensor and optics settings.

The simulators behave as one observatory: camera images reflect where the telescope points, the focuser position (star size), the filter, the rotator angle and the light panel.

### 8.2 Version 1 Hardware Drivers

Each is rewritten in Rust from the existing INDI driver, keeping its device name and properties.

| Device | Source driver | Connection | Source size | Source licence |
|---|---|---|---|---|
| Roll-off roof (Arduino controller) | [`indi-rolloffino`](https://github.com/indilib/indi-3rdparty/tree/master/indi-rolloffino) | USB serial or Wi-Fi | About 1,300 lines | LGPL 2.1 or later |
| Argent Data ADS-WS1 weather station | [`indi-argentweather`](https://github.com/gordtulloch/indi-argentweather) | Serial, 2400 baud | About 350 lines | GPL 2 or later (file headers) |
| Hydreon RG-11 rain sensor (through an Arduino Nano) | [`indi-hydreon`](https://github.com/gordtulloch/indi-hydreon) | USB serial, 9600 baud | About 180 lines | GPL 2 or later |

All three licences allow translation into a GPL-3.0 program. The Arduino sketches are not changed.

**Roof safety.** This driver moves a real roof, so the SRS must define:

- **Mount interlock.** The roof must not close onto an unparked telescope. The driver can only check a mount that Quantum can see. A mount connected some other way, such as a Seestar over Alpaca, is invisible to it, so Galileo or the roof hardware must enforce the interlock there.
- **Loss of contact** with the controller, or a driver or server restart, during movement. A restart must never move the roof by itself.
- **Unknown is unsafe.** A silent or unreadable weather station or rain sensor reports unsafe, never the last good reading.

## 9. Non-Functional Requirement Domains

| ID Prefix | Domain | Scope Description |
|---|---|---|
| `NFR-COMPAT` | Compatibility | Named client applications and versions are tested each release |
| `NFR-PERF` | Performance | Large images do not delay other devices' messages |
| `NFR-REL` | Reliability | Runs overnight without leaks or stalls; a slow client does not block others |
| `NFR-PORT` | Portability | Every change builds and tests on all four platforms (Section 7), with the same features on each |
| `NFR-SEC` | Security | Listens on localhost by default; exposing it to the network is a deliberate choice. INDI itself has no authentication. Management and driver interfaces require a token |
| `NFR-INSTALL` | Installability | No separately installed dependencies |

## 10. Stakeholders and Primary Personas

| Persona | Primary Interests |
|---|---|
| Galileo user on Windows (primary) | Install and run from the plugin, with nothing else to set up |
| Client application developer (including Galileo) | A realistic set of devices to test against on Windows |
| Driver author | A small, clear framework and documented interface |
| Observatory operator | Dependable roof and weather safety from version 1 |
| Astrophotographer (Phase 2 onward) | Reliable control of mounts and cameras without Linux |

Version 1 runs the observatory's roof and weather safety on real equipment. Imaging is simulated only; real mounts and cameras start in Phase 2.

## 11. Assumptions and Constraints

- **C1** — Quantum is GPL-3.0. INDI source may be studied, and translated where its file licence is GPL-3.0-compatible; each such file is checked and attributed.
- **C2** — Client compatibility is judged by the behaviour of real clients, not only by the published protocol.
- **C3** — The product must not imply endorsement by the INDI project.
- **A1** — Target clients use only TCP and the XML protocol, with no dependence on features private to `indiserver`. To be verified in Phase 0.

## 12. Issues and Challenges

### I1. Compatibility is more than the protocol
The XML protocol is small. Much of what clients rely on is convention: standard property names, device-interface flags, the order in which properties appear, state transitions during a slew or exposure, and image format. Mismatches show up as a client silently doing nothing. Mitigation: record sessions between real clients and INDI's own simulators on Linux, and turn them into automated comparison tests. INDI is used here as a reference for testing, not as a dependency.

### I2. A realistic camera simulator is the hardest simulator
Autofocus, plate solving and guiding only work against images with real star positions, sizes that vary with focus, and offsets that respond to guide pulses. That needs star data, a rendering model, and a FITS writer.

Quantum will not use GSC, on which INDI's camera simulator relies. It will use openly licensed star data, read directly by the simulator with no external program:

| Catalogue | Size | Licence | Assessment |
|---|---|---|---|
| [Tycho-2](https://www.cosmos.esa.int/web/hipparcos/tycho-2) | 2.5 million stars, about 99% complete to V 11 | [Debian lists BSD-2-Clause](https://sources.debian.org/copyright/license/tycho2/2-5/), based on an author's email | **Default, bundled** |
| [Gaia DR3](https://www.cosmos.esa.int/web/gaia-users/license) | Far deeper | CC BY-NC 3.0 IGO (non-commercial) | **Optional**, for non-commercial use only; not bundled |
| [HYG](https://codeberg.org/astronexus/hyg) | About 120,000 stars | CC BY-SA 4.0 | Too sparse for plate solving or guiding |

Tycho-2 averages about 60 stars per square degree, and fewer away from the Milky Way. That should serve wide and moderate fields, but small fields (long focal lengths, small guide sensors) may have too few stars to solve or guide on. The simulator therefore offers Gaia DR3 as an option for non-commercial use. Phase 0 tested this with ASTAP: a field of 0.95° × 0.76° solved at 95 % of positions across the sky, 0.76° × 0.61° at 90 %, and 0.51° × 0.41° at only 70 %. The minimum supported field with Tycho-2 is 0.75° × 0.6°.

**Gaia option.** Tycho-2 is the default and works with no setup. A user who needs more depth can enable Gaia DR3:

- It is off by default and never included in the installer.
- A command downloads a magnitude-limited subset from ESA to the user's machine and converts it, so Quantum does not redistribute Gaia data.
- Before downloading, the user is shown the CC BY-NC 3.0 IGO terms and confirms that their use is non-commercial.
- ESA attribution is recorded with the data and shown by the software.
- The non-commercial limit applies to the Gaia data, not to Quantum, which remains GPL-3.0. Commercial users stay on Tycho-2 unless they make their own arrangement with ESA.

### I3. Image delivery
INDI clients receive images as Base64 inside XML, about a third larger than the raw data. Quantum cannot change this without breaking clients, but it can encode incrementally and keep image traffic from blocking other messages.

### I4. Two protocols to maintain
The server translates between the JSON driver interface and INDI XML. A feature the model cannot express cannot reach clients. The model must therefore cover INDI's property types faithfully, while staying free of XML details.

### I5. No existing drivers
Every real device will need a new driver, and existing INDI drivers hold years of fixes for hardware quirks. Quantum will support few devices for a long time. Chaining to a remote `indiserver` is the way to reach the rest.

### I6. Hardware
Version 1 brings serial and network connections, and so needs testing with the real devices on each platform claimed as supported; simulated devices are not enough. It does not yet cover USB or vendor SDKs. Vendor camera SDKs are C libraries, needing `unsafe` wrappers, and some may have licences incompatible with GPL-3.0 linking, to be checked per vendor before Phase 2 work.

### I7. Client support for Windows
Clients that only run on the same machine as `indiserver`, or that start `indiserver` themselves (KStars can), may need to be configured to connect to a remote server at `localhost`. To be confirmed in Phase 0.

## 13. Risks

| Risk | Impact | Mitigation |
|---|---|---|
| Clients behave differently against Quantum (I1) | High | Phase 0 compatibility test; recorded-session tests |
| Camera simulator grows into a project of its own (I2) | Medium-High | Define "good enough" as: autofocus, plate solve and guide all succeed |
| A roof driver fault damages equipment or leaves it exposed to weather | High | Safety requirements in Section 8.2; fault testing with the roof supervised; a hardware limit and manual control that do not depend on Quantum |
| Single maintainer capacity | Medium | Narrow scope; phase hardware support |

## 14. Phasing and Success Criteria

| Phase | Content | Exit criterion |
|---|---|---|
| 0 — Compatibility proof | Server, `LINK`, minimal telescope and camera simulators | KStars and Galileo both connect, slew and receive an image, on all four platforms |
| 1 — Version 1 | All simulators (Section 8.1), the three hardware drivers (Section 8.2), `SNOOP`, `MGMT`; Windows package and plugin support; builds for the other three platforms | On a clean Windows PC, a user installs through the Galileo plugin and completes a simulated session (slew, focus, plate solve, guide, capture), and the same session succeeds from KStars against a standalone install without Galileo; the roof, weather and rain drivers run unattended overnight on real equipment |
| 2 | Mount, camera and other hardware drivers, `CHAIN`, `UI` | An unattended overnight imaging session on real equipment |

## 15. Open Decisions

| # | Decision | Outcome |
|---|---|---|
| D1 | Server-to-driver transport | **Decided:** WebSocket with JSON and binary frames (Section 6.1) |
| D2 | Which clients must work | **Decided:** KStars/EKOS, PHD2, CCDciel, Galileo |
| D3 | Star data for the camera simulator (GSC ruled out) | **Decided:** Tycho-2 by default; optional Gaia DR3 for non-commercial use (I2) |
| D4 | Project name | **Decided:** Quantum |
| D5 | How the plugin adds and removes drivers on Windows | **Decided:** REST API (Section 6.3); the control pipe (Section 6.2) is the alternative |

## 16. Path to SRS / SDD / Traceability Matrix

1. **SRS** — decompose Sections 8–9 into testable "shall" requirements numbered `<PREFIX>-###`, keeping priority and phase.
2. **SDD** — architecture and components; record D1–D3 and D5 as ADRs.
3. **RTM** — SRS requirement ID → SDD component → test case.

## 17. Glossary

| Term | Definition |
|---|---|
| INDI | Instrument Neutral Distributed Interface — protocol and driver framework for astronomical devices |
| BLOB | Binary large object; in INDI, mainly image data |
| Snooping | A driver reading another device's properties |
| FITS | The standard astronomical image format |

## 18. References

- INDI: https://indilib.org/ and https://github.com/indilib/indi
- INDI protocol description: https://docs.indilib.org/
- INDI on Windows with WSL: https://indilib.org/tutorials/indi-on-windows.html
- Galileo PSD (template for this document): `../Galileo/docs/PSD.md`

---

*This document is a living draft. Findings from Phase 0 may revise it.*
