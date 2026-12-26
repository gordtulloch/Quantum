# Quantum — SRS (Software Requirements Specification)

| | |
|---|---|
| **Project** | Quantum — a cross-platform, INDI-compatible device server written in Rust |
| **Document** | SRS (Software Requirements Specification), v0.1, draft |
| **Status** | Draft — for review |
| **Date** | 2026-12-25 |
| **Upstream document** | [PSD (Project Scope Document)](PSD.md) |
| **Downstream documents** | SDD (Software Design Description), RTM (Requirements Traceability Matrix) |

---

## 1. Introduction

### 1.1 Purpose

This SRS decomposes the requirement domains of the [PSD](PSD.md) (Sections 8–9) into numbered, verifiable requirements.

### 1.2 Scope

Covers `INDI`, `MODEL`, `LINK`, `SUP`, `SNOOP`, `SDK`, `SIM`, `MGMT`, `CLI`, `GAL`, `HW`, `CHAIN`, `UI` and the non-functional domains. Changes to Galileo's INDI Server plugin belong in that plugin's own documents; `GAL` covers only what Quantum must provide to it.

### 1.3 Requirement ID Convention

`<DOMAIN>-<###>`, in steps of 10 so that requirements can be inserted without renumbering. Hardware requirements add a device code: `HW-ZC` (ZWO camera), `HW-ZW` (ZWO filter wheel), and the deferred `HW-RF` (roof), `HW-WX` (weather station) and `HW-RN` (rain sensor).

### 1.4 Priority Convention

- **MVP** — required for version 1
- **P2** — second release phase
- **P3** — later

A value marked **†** is chosen by this document, not inherited from the PSD or existing INDI behaviour, and is open to review (Section 6).

### 1.5 Definitions

See PSD Section 17. In addition: **client** is a program connected to Quantum over the INDI protocol; **driver** is a process that provides one or more devices; **reference** is the corresponding INDI server or driver, used as the model for behaviour.

---

## 2. Overall Description

Quantum is a server process, a set of driver processes, a command-line tool and a driver framework. Clients speak INDI XML over TCP. Drivers speak a JSON protocol over WebSocket. It runs on Windows 10/11 x86-64, Linux x86-64, Linux ARM64 and macOS (Apple Silicon and Intel).

---

## 3. Functional Requirements

### 3.1 Client Front End (`INDI`)

| ID | Requirement | Priority |
|---|---|---|
| INDI-010 | The server shall accept client connections over TCP, on port 7624 by default, using INDI XML protocol version 1.7. | MVP |
| INDI-020 | The server shall answer `getProperties`, for all devices or for a named device or property, with the matching `defTextVector`, `defNumberVector`, `defSwitchVector`, `defLightVector` and `defBLOBVector` elements. | MVP |
| INDI-030 | The server shall send value and state changes as `set…Vector` elements, and pass client `newTextVector`, `newNumberVector`, `newSwitchVector` and `newBLOBVector` elements to the owning driver. | MVP |
| INDI-040 | The server shall send `delProperty` when a property or device is removed, including when its driver stops or fails. | MVP |
| INDI-050 | The server shall forward device and server `message` elements with timestamps. | MVP |
| INDI-060 | The server shall honour `enableBLOB` values `Never`, `Also` and `Only` per client, device and property, with `Never` as the default. | MVP |
| INDI-070 | The server shall deliver images as `setBLOBVector` with Base64 `oneBLOB` elements carrying the same size and format attributes as the reference. | MVP |
| INDI-080 | The server shall support `pingRequest` and `pingReply`. | MVP |
| INDI-090 | The server shall serve at least 8† clients at once, delivering each the updates it has subscribed to. | MVP |
| INDI-100 | Malformed or unknown input from a client shall not stop the server or affect other clients. | MVP |
| INDI-110 | The server shall disconnect a client whose unsent data exceeds a configurable limit (default 128 MB), and shall drop streaming frames for a client behind a second limit (default 5 MB). | MVP |

### 3.2 Device Model (`MODEL`)

| ID | Requirement | Priority |
|---|---|---|
| MODEL-010 | The model shall represent devices, property groups, and Text, Number, Switch, Light and BLOB properties with their elements, independently of any wire protocol. | MVP |
| MODEL-020 | Properties shall carry state (Idle, Ok, Busy, Alert), permission (read-only, write-only, read-write) and timeout; Switch properties shall carry their selection rule (one of many, at most one, any of many). | MVP |
| MODEL-030 | Number elements shall carry format (including sexagesimal), minimum, maximum and step, and values shall pass between driver and client without loss of precision. | MVP |
| MODEL-040 | Each device shall publish `DRIVER_INFO` with the INDI device-interface bit flags matching its capabilities. | MVP |
| MODEL-050 | Devices shall use INDI standard property and element names wherever one exists. | MVP |
| MODEL-060 | The server shall reject a client write to a read-only property or with a value outside its limits, and report it in a message. | MVP |
| MODEL-070 | Device names shall be unique within a server; a duplicate shall be refused with a logged error. | MVP |

### 3.3 Driver Interface (`LINK`)

| ID | Requirement | Priority |
|---|---|---|
| LINK-010 | Drivers and server shall exchange JSON messages over one persistent WebSocket per driver process. | MVP |
| LINK-020 | Images and other binary data shall travel as binary frames with a JSON header, not as Base64 in JSON. | MVP |
| LINK-030 | The protocol shall be versioned; the server shall refuse an incompatible driver with an explanatory error. | MVP |
| LINK-040 | A driver shall authenticate with a single-use token given to it at launch; the token shall not appear on its command line. | MVP |
| LINK-050 | The driver endpoint shall listen on the loopback interface only. | MVP |
| LINK-060 | One driver process shall be able to provide several devices. | MVP |
| LINK-070 | The protocol shall be published as a specification with a machine-readable schema, sufficient to write a driver in another language. | MVP |
| LINK-080 | Messages from one driver shall be processed in the order sent. | MVP |

### 3.4 Driver Supervisor (`SUP`)

| ID | Requirement | Priority |
|---|---|---|
| SUP-010 | The supervisor shall start and stop drivers individually while the server runs, without disturbing other drivers or clients. | MVP |
| SUP-020 | It shall restart a driver that exits unexpectedly, up to a configurable limit (default 10), with increasing delay†. | MVP |
| SUP-030 | It shall detect an unresponsive driver within 30† seconds and treat it as failed. | MVP |
| SUP-040 | No driver process shall survive the server, including when the server is forcibly terminated. | MVP |
| SUP-050 | On shutdown it shall ask drivers to stop, and terminate any that has not stopped within 5† seconds. | MVP |
| SUP-060 | A failure in one driver shall not stop the server or other drivers. | MVP |

### 3.5 Driver-to-Driver Data (`SNOOP`)

| ID | Requirement | Priority |
|---|---|---|
| SNOOP-010 | A driver shall be able to subscribe to another device's properties by device and property name, and receive current values and later changes. | MVP |
| SNOOP-020 | The subscriber shall be told when the source device disappears, and its earlier values shall then be treated as unknown. | MVP |
| SNOOP-030 | A subscription made before the source device exists shall take effect when it appears. | MVP |

### 3.6 Driver Framework (`SDK`)

| ID | Requirement | Priority |
|---|---|---|
| SDK-010 | A Rust library shall let a driver be written without knowledge of either wire protocol. | MVP |
| SDK-020 | It shall provide templates for the telescope, camera, guider, filter wheel, focuser, rotator, dome, weather, GPS and light-panel device types, each including its standard properties. | MVP |
| SDK-030 | It shall provide serial and TCP connections with timeouts, and serial port listing, behaving the same on all platforms. | MVP |
| SDK-040 | It shall save and restore device settings per user and device, and support `CONFIG_PROCESS` load, save and default. | MVP |
| SDK-050 | It shall provide a `SIMULATION` switch so hardware drivers can run without their device, and simulated data shall be identifiable as such. | MVP |
| SDK-060 | It shall let drivers be tested without a running server. | MVP |

### 3.7 Simulators (`SIM`)

| ID | Requirement | Priority |
|---|---|---|
| SIM-010 | Each simulator shall keep the reference's device name, standard properties and state transitions. | MVP |
| SIM-020 | Each simulator shall run with no hardware and no network access. | MVP |
| SIM-100 | **Telescope** shall support setting location and time, slew, sync, tracking, abort, manual motion, park and unpark, and timed guide pulses, reporting position through `EQUATORIAL_EOD_COORD` while moving. | MVP |
| SIM-110 | Telescope motion shall take time at configurable rates, and it shall apply configurable tracking drift and periodic error so that guiding has something to correct. | MVP |
| SIM-200 | **Camera** shall be one driver that can provide a main camera (`CCD Simulator`) and a guide camera (`Guide Simulator`) at the same time, each with its own sensor size, pixel size and optics settings. | MVP |
| SIM-210 | It shall support exposure, abort, subframe, binning, frame type (light, bias, dark, flat), gain, offset and simulated cooling, and deliver FITS images through `CCD1`. | MVP |
| SIM-215 | The main camera shall be able to simulate a colour sensor, delivering RGGB Bayer images with star colours and describing the pattern in `CCD_CFA` and the FITS header, with monochrome as a user choice. | MVP |
| SIM-220 | Light frames shall place catalogue stars according to the telescope's position, focal length, sensor geometry and rotator angle, with correct WCS-relevant header values (pointing, focal length, pixel size). | MVP |
| SIM-230 | Star size shall vary with focuser position, with a minimum at a configurable best focus, so that an HFR-based autofocus converges. | MVP |
| SIM-240 | Image signal shall depend on exposure, gain, filter, noise and, for flats, light-panel brightness. | MVP |
| SIM-250 | The guide camera shall accept guide pulses, and frames shall move accordingly. | MVP |
| SIM-260 | Star data shall be Tycho-2, bundled, read directly with no external program. | MVP |
| SIM-270 | Gaia DR3 shall be an optional source, never bundled and off by default, obtained by a command that downloads a magnitude-limited subset from ESA to the user's machine. | MVP |
| SIM-280 | That command shall show the CC BY-NC 3.0 IGO terms and require confirmation of non-commercial use before downloading, and Quantum shall display ESA attribution when Gaia data is in use. | MVP |
| SIM-290 | The catalogue interface shall allow further sources to be added without changing the rendering code. | P2 |
| SIM-300 | A full-frame image of the default sensor shall be ready within 2† seconds after the exposure time ends on a Raspberry Pi 5. | MVP |
| SIM-400 | **Filter wheel** shall provide named slots, settable names and timed moves (`FILTER_SLOT`, `FILTER_NAME`). | MVP |
| SIM-410 | **Focuser** shall provide absolute and relative moves, abort, travel limits and timed motion, and report a temperature. | MVP |
| SIM-420 | **Rotator** shall provide goto angle, abort, reverse and timed motion. | MVP |
| SIM-430 | **Dome** shall provide azimuth motion, shutter open and close, park, abort, and slaving to the telescope. | MVP |
| SIM-440 | **Weather station** shall provide settable weather values, thresholds and `WEATHER_STATUS`, so that unsafe conditions can be triggered on demand. | MVP |
| SIM-450 | **GPS** shall provide location and UTC time, with a configurable delay before a fix. | MVP |
| SIM-460 | **Light panel** shall provide on/off and brightness, which affect camera flat frames. | MVP |

### 3.8 Management (`MGMT`)

| ID | Requirement | Priority |
|---|---|---|
| MGMT-010 | The server shall offer a REST API on the loopback interface, on the client port plus one (7625 by default). | MVP |
| MGMT-020 | The API shall report server name, version and status, so that a caller can tell Quantum from `indiserver`. | MVP |
| MGMT-030 | The API shall list available drivers and running drivers with their state and devices, and start, stop and restart a driver. | MVP |
| MGMT-040 | The API shall provide recent log entries and allow a caller to follow new ones. | MVP |
| MGMT-050 | The API shall allow the server to be shut down cleanly. | MVP |
| MGMT-060 | Every API request other than a basic health check shall require a token, stored where only the running user can read it. | MVP |
| MGMT-070 | The API shall be versioned and documented. | MVP |
| MGMT-080 | A command-line tool shall expose the API's functions. | MVP |
| MGMT-090 | Named driver profiles shall be saved, listed and started. | MVP |

### 3.9 Standalone Server (`CLI`)

| ID | Requirement | Priority |
|---|---|---|
| CLI-010 | Quantum shall run standalone with no dependence on Galileo. | MVP |
| CLI-020 | It shall accept drivers as command-line arguments, using the reference executable names for the drivers it provides. | MVP |
| CLI-030 | It shall accept `-p` (port), `-v`, `-vv`, `-vvv` (verbosity), `-r` (restart limit), `-m` and `-d` (the limits of INDI-110), `-l` (log directory) and `-f` (control pipe), with the reference's meanings. | MVP |
| CLI-040 | An unsupported option or unknown driver shall produce a clear error naming it. | MVP |
| CLI-050 | The control pipe shall be a FIFO on Linux and macOS and a named pipe on Windows. | MVP |
| CLI-060 | It shall accept `start <driver>` and `stop <driver>` lines, with the `-n "name"` and `-c "config"` arguments. The `-s` and `-p` arguments shall be accepted and reported as unsupported. | MVP |
| CLI-070 | An option shall set the address to listen on for clients (see NFR-SEC-010). | MVP |
| CLI-080 | The `-u` (Unix socket) option shall be accepted and ignored with a warning. | MVP |

### 3.10 Galileo Integration (`GAL`)

| ID | Requirement | Priority |
|---|---|---|
| GAL-010 | Each release shall produce a Windows x86-64 package suitable for the `win_x64-stable` and `win_x64-latest` slots of the plugin's signed index, with its size, SHA-256, version and build record. | MVP |
| GAL-020 | The package shall install per user, without administrator rights, and uninstall completely. | MVP |
| GAL-030 | The package shall be installable and verifiable without user interaction, so the plugin can drive it. | MVP |
| GAL-040 | The package shall include driver description XML in INDI's `drivers.xml` format, listing every driver it provides. | MVP |
| GAL-050 | Every function the plugin needs (start, detect and adopt, add and remove drivers, read logs, stop) shall be available through the command line and REST API. | MVP |
| GAL-060 | A detached server shall keep running when the program that started it exits, and shall be discoverable afterwards, including its API address and token location. | MVP |
| GAL-070 | The plugin shall be able to request a stop-with-parent lifetime, under which the server exits when the parent process does. | MVP |
| GAL-080 | Starting a second server on a port already in use shall fail with an error identifying the conflict. | MVP |
| GAL-090 | Package publication shall be a separate, deliberate step run by the owner; a build shall never publish. | MVP |

### 3.11 Hardware Drivers (`HW`)

#### General

| ID | Requirement | Priority |
|---|---|---|
| HW-010 | Each driver shall be written in Rust, keeping the reference's program name, device name, standard properties and device protocol. | MVP |
| HW-020 | A reply that is missing, late, malformed or negative shall never be treated as success or as a safe condition. | MVP |
| HW-030 | A value that cannot be read shall be reported as unknown (property state Alert), not left showing as current. | MVP |
| HW-040 | A driver shall recover after its device is disconnected and reconnected, without a server restart. | MVP |
| HW-050 | Connecting, reconnecting or restarting a driver shall not by itself cause any physical movement or change an output. | MVP |

#### ZWO ASI camera (`HW-ZC`, device `ZWO CCD <model>`)

| ID | Requirement | Priority |
|---|---|---|
| HW-ZC-010 | The driver shall use ZWO's ASI Camera SDK, loaded when it starts, and name its device after the connected model. | MVP |
| HW-ZC-020 | It shall take light, dark, flat and bias exposures without blocking other requests, deliver 16-bit FITS, and allow an exposure to be aborted. | MVP |
| HW-ZC-030 | It shall support subframes and the binning the camera offers, adjusting sizes to the SDK's rules. | MVP |
| HW-ZC-040 | It shall offer the camera's writable settings, including gain and offset, under `CCD_CONTROLS` with the SDK's names. | MVP |
| HW-ZC-050 | For a cooled camera it shall report temperature and cooler power, and set a target temperature. | MVP |
| HW-ZC-060 | For a colour camera it shall publish the Bayer pattern and record it in the image header. | MVP |
| HW-ZC-070 | It shall report removal of the camera and allow reconnection. | MVP |

The first version has no video streaming and no ST4 guiding, and drives one camera.

#### ZWO EFW filter wheel (`HW-ZW`, device `ZWO EFW`)

| ID | Requirement | Priority |
|---|---|---|
| HW-ZW-010 | The driver shall use ZWO's EFW SDK and take the number of slots from the wheel. | MVP |
| HW-ZW-020 | It shall move to a chosen slot, showing busy until the wheel stops. | MVP |
| HW-ZW-030 | It shall save filter names, and offer calibration and unidirectional motion. | MVP |

#### Deferred: observatory drivers

The three drivers below are not part of version 1: the devices are installed in the observatory and cannot conveniently be tested (PSD Section 8.2).

#### Roll-off roof (`HW-RF`, device `RollOff ino`)

| ID | Requirement | Priority |
|---|---|---|
| HW-RF-010 | The driver shall connect to the controller by serial port or TCP. | Deferred |
| HW-RF-020 | It shall open, close (park), and abort using the existing `(CON…)`, `(GET:…)` and `(SET:…)` messages, and accept only an explicit `ACK` reply as success. | Deferred |
| HW-RF-030 | It shall report opened, closed, moving, locked and auxiliary status from the controller, and Alert when both limit switches, or neither with no motion in progress, are reported. | Deferred |
| HW-RF-040 | On loss of contact, roof position shall be reported as unknown; the last limit-switch values shall not be presented as current. | Deferred |
| HW-RF-050 | It shall refuse to move while the controller reports the roof externally locked. | Deferred |
| HW-RF-060 | It shall refuse to close when its parking policy makes the telescope lock the roof and the telescope is not confirmed parked. An unknown telescope state counts as not parked. | Deferred |
| HW-RF-070 | The telescope lock policy shall be on by default† when a telescope is configured. With no telescope configured, the driver shall state plainly that no mount interlock is active. | Deferred |
| HW-RF-080 | Movement not completed within the timeout (default 120 s, range 1–300 s) shall be reported as a fault. The driver shall send no further movement command on its own. | Deferred |
| HW-RF-090 | A request to move while the roof is already moving shall send no command. | Deferred |
| HW-RF-100 | On start-up and reconnection the driver shall read the roof's state from the controller. With neither limit reached it shall report the roof as between limits and possibly moving (Alert), since the controller does not report movement. | Deferred |
| HW-RF-110 | It shall provide the lock and auxiliary switches and the controller's optional inputs and outputs (up to 8). | Deferred |

#### Argent ADS-WS1 weather station (`HW-WX`, device `Argent ADS-WS1`)

| ID | Requirement | Priority |
|---|---|---|
| HW-WX-010 | The driver shall read the station's 52-byte packets at 2400 baud 8N1. | Deferred |
| HW-WX-020 | It shall use the newest complete packet received, discarding older buffered ones. | Deferred |
| HW-WX-030 | It shall reject a packet with a wrong header, wrong length or non-hexadecimal field. | Deferred |
| HW-WX-040 | It shall decode negative temperatures correctly. The station's encoding (assumed signed 16-bit†) shall be confirmed against its documentation or hardware. | Deferred |
| HW-WX-050 | It shall report outdoor temperature, humidity, pressure, wind speed, one-minute average wind, dew point and today's rain as weather parameters, and indoor values, wind direction and long-term rain for information. | Deferred |
| HW-WX-060 | Default safe limits shall be: temperature −10 to 35 °C; humidity 0–90 %; pressure 980–1040 mbar; wind and average wind 0–50 km/h; dew point −20 to 30 °C; today's rain 0 mm. Limits shall be user-settable. Wind, average wind and rain shall be critical parameters. | Deferred |
| HW-WX-070 | With no valid packet for 30† seconds, weather status shall be Alert. | Deferred |

#### Hydreon RG-11 rain sensor (`HW-RN`, device `Hydreon RG-11`)

| ID | Requirement | Priority |
|---|---|---|
| HW-RN-010 | The driver shall query the Arduino with `S#` over serial at 9600 baud 8N1, and read a `#`-terminated reply. | Deferred |
| HW-RN-020 | `safe` shall set the rain parameter to 0 and `notsafe` to 1 (critical, Alert). | Deferred |
| HW-RN-030 | Any other reply, or no reply, shall set weather status to Alert. | Deferred |
| HW-RN-040 | After opening the port it shall allow for the Arduino resetting and discard start-up output before the first query. | Deferred |
| HW-RN-050 | It shall keep the existing delays around a query (2 s after sending and 2 s before reading) unless testing on hardware shows shorter ones are reliable, and shall not block other devices while waiting. | Deferred |

### 3.12 Server Chaining (`CHAIN`) and Server Manager (`UI`)

| ID | Requirement | Priority |
|---|---|---|
| CHAIN-010 | The server shall connect to a remote `indiserver` or Quantum server given as `[device]@host[:port]` and expose its devices as its own. | P2 |
| CHAIN-020 | It shall remove those devices when the link is lost and restore them on reconnection. | P2 |
| UI-010 | A web interface shall let a user start and stop the server and see its state, running drivers, devices and log, without Galileo. | MVP |
| UI-020 | It shall offer the installed drivers grouped by type, with search, and a list of selected drivers that is remembered; while the server runs, changing the list shall start or stop drivers. | MVP |
| UI-030 | It shall offer the client port, starting the server with the interface, and whether the server stops when the interface does. It shall adopt a server already running. | MVP |
| UI-040 | It shall be served on the loopback interface only and refuse requests made by other web sites. | MVP |

---

## 4. Non-Functional Requirements

| ID | Requirement | Priority |
|---|---|---|
| NFR-COMPAT-010 | KStars/EKOS, PHD2, CCDciel and Galileo shall each connect and operate the devices they support, with no change to the client. Tested client versions shall be recorded with each release. | MVP |
| NFR-COMPAT-020 | Recorded sessions against the reference server and simulators shall form automated comparison tests. | MVP |
| NFR-PERF-010 | While a 50† MB image is being delivered, updates from other devices shall be delayed by no more than 500† ms on the loopback interface. | MVP |
| NFR-PERF-020 | With all simulators idle, the server and drivers together shall use under 5† % of one Raspberry Pi 5 core. | MVP |
| NFR-REL-010 | A 12-hour simulated session shall complete with no crash, stall or steadily growing memory use. | MVP |
| NFR-REL-020 | A slow or stalled client shall not delay others. | MVP |
| NFR-REL-030 | The ZWO drivers shall run unattended on real equipment for at least one full night, including a deliberate disconnection of each device, before release. | MVP |
| NFR-PORT-010 | Every change shall build and pass automated tests on all four platforms. | MVP |
| NFR-PORT-020 | All version 1 functions shall be available on all four platforms. | MVP |
| NFR-SEC-010 | The server shall listen for clients on the loopback interface by default; listening on other addresses shall require an explicit option and log a warning that INDI has no authentication. | MVP |
| NFR-SEC-020 | The management and driver interfaces shall require their tokens, and tokens shall not be written to logs. | MVP |
| NFR-SEC-030 | Input from clients, drivers and devices shall be size-limited and validated. | MVP |
| NFR-INSTALL-010 | No separately installed runtime or library shall be required. | MVP |
| NFR-INSTALL-020 | Each platform's package shall be of the kind given in PSD Section 7; the macOS installer shall be signed and notarized. | MVP |
| NFR-LIC-010 | Quantum shall be distributed under GPL-3.0; every translated source file and bundled data set shall be attributed with its licence. | MVP |

---

## 5. Verification Notes

- Protocol, model, supervisor and simulator requirements are verified by automated tests; `NFR-COMPAT` additionally by the named clients.
- Hardware requirements are verified both in simulation and on the real devices. Fault cases (silent device, negative reply, disconnection during movement) use a fake device on all platforms.
- If the deferred roof driver is taken up, tests involving movement are run with the roof supervised.

## 6. Open Items

| # | Item |
|---|---|
| O1 | Confirm the values marked † (INDI-090, SUP-020/030/050, SIM-300, HW-RF-070, HW-WX-040/070, NFR-PERF-010/020). |
| O2 | Phase 0: check that the target clients need nothing private to `indiserver` (PSD A1), and that `drivers.xml` is all the Galileo plugin reads. |
| O3 | **Closed 2026-12-25** (ASTAP only). With Tycho-2, 117 of 118 main-camera frames holding 15 or more catalogue stars solved. A field of 0.95° × 0.76° solved at 57 of 60 positions across the sky, 0.76° × 0.61° at 54, and 0.51° × 0.41° at 42. The minimum supported field with Tycho-2 is set at 0.75° × 0.6°† (about 90 % of the sky); narrower fields need the Gaia option (SIM-270). With Gaia, three 0.51° × 0.41° fields that fail with Tycho-2 solved when the download reached magnitude 15 (only one did at 13). |
| O4 | Deferred with the roof driver: Who enforces the roof interlock for mounts Quantum cannot see, such as a Seestar over Alpaca (PSD Section 8.2). This needs a requirement in Galileo or a hardware measure. |
| O5 | Whether the Windows package is code-signed. |
| O6 | Deferred with the weather driver: Argent ADS-WS1 rain: the existing driver publishes today's total under `WEATHER_RAIN_HOUR`, so rain leaves the station unsafe until the daily reset. Version 1 keeps this; confirm that it is intended. |

---

*This document is a living draft.*
