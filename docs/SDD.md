# Quantum — SDD (Software Design Description)

| | |
|---|---|
| **Project** | Quantum — a cross-platform, INDI-compatible device server written in Rust |
| **Document** | SDD (Software Design Description), v0.1, draft |
| **Status** | Draft — for review |
| **Date** | 2026-12-25 |
| **Upstream documents** | [PSD](PSD.md), [SRS](SRS.md) |
| **Downstream document** | [RTM](RTM.md) |

Nothing described here has been built. Library choices are proposals to be confirmed in Phase 0.

---

## 1. Design Principles

1. **Protocols live at the edges.** The core model knows neither INDI XML nor the driver JSON.
2. **Drivers are processes.** A crash or hang is contained.
3. **Unknown is a state.** A missing reading is represented as unknown, never as the last value or zero.
4. **One code path per platform difference.** Operating-system code is confined to one crate.

---

## 2. Architecture Decisions

| ADR | Decision | Reason | Consequence |
|---|---|---|---|
| ADR-001 | Server-to-driver transport is WebSocket carrying JSON and binary frames (PSD D1) | Two-way, event-driven, usable from any language and later over a network | Existing INDI drivers cannot be attached |
| ADR-002 | Management uses REST (PSD D5) | Request/response suits start, stop and status | A second interface to version |
| ADR-003 | Tycho-2 bundled; Gaia DR3 downloaded by the user (PSD D3) | Redistributable default; Gaia is non-commercial | Small fields may lack stars with the default |
| ADR-004 | Async runtime is Tokio; blocking serial I/O runs on a dedicated thread per port | One model for sockets and pipes on all platforms | Serial code communicates by channels |
| ADR-005 | Quantum writes FITS itself | Avoids a C dependency (`cfitsio`) | Only the subset Quantum produces is supported |
| ADR-006 | Each driver watches its standard input, and exits when it closes | Works on all platforms, even if the server is killed | Standard input is reserved |
| ADR-007 | Drivers are resolved only from Quantum's own installation | On Linux and macOS, upstream INDI uses the same executable names | Third-party drivers need an explicit registration step (later) |

---

## 3. Structure

### 3.1 Cargo workspace

| Crate | Contents | Domains |
|---|---|---|
| `quantum-model` | Device and property types, standard names, validation | `MODEL` |
| `quantum-link` | Driver protocol messages, schema, framing | `LINK` |
| `quantum-indi` | INDI XML parsing, writing and client sessions | `INDI` |
| `quantum-platform` | Processes, control pipe, paths, serial enumeration, file permissions | cross-cutting |
| `quantum-server` | Router, supervisor, snooping, REST API, command line | `SUP`, `SNOOP`, `MGMT`, `CLI` |
| `quantum-driver` | Driver framework: device templates, connections, settings, test harness | `SDK` |
| `quantum-sky` | Star catalogues, projection, image rendering, FITS writer | `SIM` |
| `quantumctl` | Command-line management tool | `MGMT` |
| `drivers/*` | One binary crate per driver | `SIM`, `HW` |

### 3.2 Main dependencies

`tokio`, `axum` (REST and WebSocket server), `tokio-tungstenite` (driver side), `serde`/`serde_json`, `quick-xml`, `base64`, `serialport`, `clap`, `tracing`, `windows-sys`, `libc`. Each must have a GPL-3.0-compatible licence, checked automatically in CI.

### 3.3 Runtime view

```
                 quantum (server process)
  TCP 7624   +--------------------------------------+
 ----------> | ClientSession (one task each)        |
             |        |                             |
             |     Router  <-- ModelStore           |     child processes
 REST 7625   |        |                             |   +---------------------+
 ----------> | ApiService   Supervisor -- spawn ----+-> | driver executable   |
             |        DriverSession (one per process)| <-+ (connects back)     |
  control    |        ^                             |   +---------------------+
  pipe ----> | ControlPipe                          |
             +--------------------------------------+
                 loopback link listener (random port)
```

The **Router** is a single task that owns the model store. All changes pass through it as messages, so no locks guard the model and ordering is preserved (`LINK-080`).

---

## 4. Component Design

### 4.1 Model (`quantum-model`)

```
Device   { name, interface_flags, properties }
Property { name, label, group, state, permission, timeout, kind }
kind     = Text[..] | Number[{format,min,max,step,value}] | Switch(rule)[..] | Light[..] | Blob[..]
value    = Known(T) | Unknown
```

Numbers are `f64`, serialised with round-trip precision. `Unknown` is published to INDI clients as state Alert; the element keeps its last number only because the protocol requires one, with a message saying it is stale. Writes are validated here (permission, limits, switch rule) before reaching a driver. Standard names are constants, so a misspelling fails to compile.

### 4.2 INDI front end (`quantum-indi`)

- A streaming XML reader splits the TCP stream into top-level elements. Element size, nesting depth and attribute count are limited; a parse error closes only that client's connection.
- Each `ClientSession` holds its subscriptions (from `getProperties`) and BLOB policy per device and property.
- Outbound messages go to a per-client bounded queue measured in bytes. Over the streaming limit, new frames are dropped; over the hard limit, the client is disconnected. The Router never waits on a client.
- Images are shared between sessions by reference count and Base64-encoded in chunks while writing.
- An XML element cannot be interrupted on one connection, so updates for a client queue behind an image being sent to **that** client. Other clients are unaffected. `NFR-PERF-010` is measured with this in mind.
- `pingRequest` is answered with `pingReply`.

### 4.3 Driver protocol (`quantum-link`)

Text frames are JSON objects with a `type` field. Binary frames are a 4-byte header length, a JSON header, then the data.

| Direction | `type` | Purpose |
|---|---|---|
| Driver → server | `hello` | Protocol version, token, driver name and version |
| Server → driver | `welcome` / `reject` | Accept, or refuse with a reason |
| Driver → server | `define`, `update`, `delete`, `message` | Properties and device messages |
| Server → driver | `write` | A validated client request |
| Driver → server | `subscribe`, `unsubscribe` | Snooping |
| Server → driver | `snoop`, `snoop_gone` | Source values, or source removed |
| Both | `ping`, `pong` | Liveness |
| Server → driver | `shutdown` | Stop cleanly |
| Driver → server | binary `blob` | Device, property, element, format, size |

```json
{"type":"update","device":"Focuser Simulator","property":"ABS_FOCUS_POSITION",
 "state":"Busy","elements":{"FOCUS_ABSOLUTE_POSITION":24000}}
```

The protocol has a major and minor version. A different major version is rejected; unknown fields are ignored. A JSON Schema is generated from the Rust types and published with each release.

### 4.4 Supervisor

**Launch.** The server creates a single-use token, starts the executable and writes one line to its standard input: the link address and token. The pipe stays open for the life of the server (ADR-006). A watchdog thread in the driver, independent of the async runtime, exits the process on end of file.

**Extra containment:**

| Platform | Mechanism |
|---|---|
| Windows | Job Object with kill-on-close |
| Linux | Parent-death signal, set from a thread that lives as long as the server |
| macOS | The standard-input watchdog only; each driver also has its own process group for forced stop |

**State machine:** `Starting → Running → Stopping → Stopped`, and `Running → Failed → Backoff → Starting`. Failure means exit, link loss, or no `pong` for 30 s. Back-off doubles from 1 s to 60 s; after the restart limit the driver stays `Failed`. A run of 10 minutes resets the count. On failure the Router removes the driver's devices and sends `delProperty`.

A restart never replays earlier `write` messages, so no movement is repeated (`HW-050`).

### 4.5 Snooping

The Router keeps a table of subscriptions by (device, property), including for devices not yet present. On subscribe it sends current values; on change, a `snoop`; on removal, `snoop_gone`, after which the framework marks the cached values `Unknown`.

### 4.6 Driver framework (`quantum-driver`)

A driver implements a `Driver` trait and one trait per device type it offers (`Telescope`, `Camera`, `Guider`, `FilterWheel`, `Focuser`, `Rotator`, `Dome`, `Weather`, `Gps`, `LightPanel`). The framework defines the standard properties and calls methods such as `goto`, `park` or `start_exposure`; the driver reports progress through a handle. Common behaviour (`CONNECTION`, `DRIVER_INFO`, `CONFIG_PROCESS`, `SIMULATION`, logging) is supplied.

- **Connections:** serial and TCP behind one `Transport` trait with `write`, `read_until(byte, timeout)` and `discard_input`. A `FakeTransport` scripts replies, delays and disconnections for tests.
- **Settings:** one JSON file per device in the user's configuration folder, written atomically. INDI's own configuration files are not read or changed.
- **Test harness:** runs a driver in-process against a fake server.

### 4.7 Management and command line

REST (`axum`) is served on loopback, by default on the client port plus one (7625); `--api-port` changes it and 0 turns it off. A port in use is an error.

| Method and path (`/api/v1`) | Purpose |
|---|---|
| `GET /health` | Liveness; no token |
| `GET /status` | Product, version, process, ports, uptime |
| `GET /drivers` | Available drivers, with label and group |
| `GET /drivers/running` | State, process, restarts and devices of each |
| `POST /drivers/{name}`, `DELETE /drivers/{name}`, `POST /drivers/{name}/restart` | Start, stop, restart |
| `GET /log?after=<n>` | Lines after number `n`; a caller follows the log by repeating |
| `POST /shutdown` | Clean shutdown |

The token is random, created at start-up, and written with the process ID and ports to `server-<port>.json` in the user's configuration folder (private under the profile on Windows, mode 0600 elsewhere). That file lets a later program find and adopt a detached server (`GAL-060`); it is removed on a clean exit, and a stale one is recognised because the server does not answer. `--stop-with-parent` makes the server exit when its standard input closes (`GAL-070`). Profiles (`MGMT-090`) and `quantumctl` are not built.

**Control pipe.** `-f <path>` creates a FIFO on Linux and macOS. On Windows the value names a pipe (`\\.\pipe\<name>`), restricted to the current user. Both feed the same line parser as the API.

**Additional options:** `--bind <address>` (default loopback), `--api-port`, `--exit-with-parent <pid>` (`GAL-070`).

### 4.8 Platform layer (`quantum-platform`)

| Concern | Windows | Linux | macOS |
|---|---|---|---|
| Configuration | `%APPDATA%\Quantum` | XDG configuration folder | `~/Library/Application Support/Quantum` |
| Logs and state | `%LOCALAPPDATA%\Quantum` | XDG state folder | `~/Library/Logs/Quantum`, support folder |
| Serial names | `COMn` (including above `COM9`) | `/dev/serial/by-id`, `/dev/tty*` | `/dev/cu.*` |

---

## 5. Simulators

### 5.1 Shared behaviour

The simulators are ordinary drivers. They form one observatory by snooping: the camera follows the telescope, focuser, filter wheel, rotator and light panel; the dome can follow the telescope. All timing uses an injectable clock so tests can run faster than real time.

| Driver executable | Device(s) |
|---|---|
| `indi_simulator_telescope` | Telescope Simulator |
| `indi_simulator_ccd`, `indi_simulator_guide` | One program; the name used selects `CCD Simulator` or `Guide Simulator` |
| `indi_simulator_wheel`, `_focus`, `_rotator`, `_dome`, `_weather`, `_gps`, `_lightpanel` | One device each |

The exact property sets are captured from the reference simulators on Linux and stored as test fixtures (`SIM-010`, `NFR-COMPAT-020`).

### 5.2 Telescope

Keeps a true pointing and a reported pointing. Slews move at configured rates; tracking applies drift and sinusoidal periodic error to the true pointing; timed guide pulses correct it. Cameras render the true pointing.

### 5.3 Camera and sky (`quantum-sky`)

1. Convert the pointing (epoch of date) to the catalogue epoch.
2. Select stars in a cone covering the sensor diagonal.
3. Project them (gnomonic) with focal length, pixel size and rotator angle.
4. Draw each star with a Moffat profile. Width combines seeing with defocus: `fwhm = sqrt(seeing² + (k·(position − best))²)`.
5. Scale flux by magnitude, aperture, exposure, filter and gain.
6. Add sky background, dark current, bias, vignetting, read noise and shot noise. Flats take their level from the light panel.
7. Write 16-bit FITS with pointing, focal length, pixel size, binning, temperature, filter and timestamps.

A colour sensor is an RGGB mosaic: each pixel takes its colour's sensitivity, the filter's passband and the star's colour. Binned frames are monochrome.

A random seed is configurable so tests are repeatable.

**Guiding.** Pulses sent to the telescope move both cameras. Pulses sent to the guide camera (its own guide port) change an offset that it publishes and both cameras apply.

### 5.4 Catalogues

`trait StarCatalogue { fn cone(centre, radius, faintest) -> Stars }`

A build tool converts Tycho-2 into a binary file divided into sky cells, with 11 bytes per star (position, magnitude and colour). Proper motion is ignored: acceptable for simulation, and to be confirmed by the plate-solving test (SRS O3). The same format holds the Gaia subset.

`quantum-gaia` (a separate program; it may later be reached through `quantumctl`) shows the licence, requires typed confirmation, queries ESA's Gaia archive, converts the result and stores it in the user's configuration folder. It fetches either a circle (default magnitude 15) or the whole sky in HEALPix tiles (default 13), splitting any tile over the archive's 50,000-row reply limit and keeping finished tiles so a download can resume. It is never run automatically. The camera uses it when `SIM_CATALOGUE` selects Gaia, shows the attribution, and falls back to Tycho-2 where the download has no stars.

### 5.5 Other simulators

Filter wheel, focuser, rotator, dome and light panel are timed state machines with limits and abort. Weather values and thresholds are writable so that any safety state can be produced. GPS reports a fix after a configurable delay.

---

## 6. Hardware Drivers

### 6.0 ZWO camera and filter wheel

Crate `drivers/zwo`, programs `indi_asi_ccd` and `indi_asi_wheel`. `sdk` declares the parts of ZWO's C interfaces that are used and loads the libraries with `libloading` from beside the program (or `QUANTUM_ZWO_SDK`), never from the system search path, so that building needs no SDK. Each library sits behind a trait, with a simulated implementation (`QUANTUM_ZWO_FAKE=1`; device names end "(simulated)").

A device opens its hardware before connecting (`Device::open`); failure leaves it disconnected with a message. The server's shutdown message closes it. Exposures are started and then polled on the driver's tick, so abort and temperature readings work meanwhile. Connecting reads the cooler and wheel position and changes neither (`HW-050`).

The sections below are the design of the deferred observatory drivers.

### 6.1 Roll-off roof

**Messages** (existing Arduino protocol): `(CON:0:0)`, `(GET:OPENED|CLOSED|LOCKED|AUXSTATE:0)`, `(SET:OPEN|CLOSE|ABORT|LOCK|AUXSET:ON|OFF)`. A reply is parsed into verb, target and value; only `ACK` with a matching target succeeds. Anything else is a failure.

**State** is derived, not remembered:

| Opened | Closed | Commanded movement | State |
|---|---|---|---|
| yes | no | — | Open |
| no | yes | — | Closed |
| no | no | open or close, within timeout | Opening or Closing |
| no | no | none | Between limits (Alert): may be stopped or moving |
| no | no | timed out | Fault |
| yes | yes | — | Fault |
| unreadable | unreadable | — | Unknown |

The controller does not report movement. After a restart with neither limit set, the driver therefore reports *Between limits* until a limit is reached.

**Close permission**, checked immediately before sending: controller contact is good, the roof is not locked, no movement is commanded, and, if the telescope lock policy is on, the telescope's snooped `TELESCOPE_PARK` is confirmed parked. Missing or unknown values refuse the command. If the telescope leaves park during closing, the driver sends nothing automatically (stopping or reversing may be worse with some openers) but raises an Alert message.

**Abort** is sent only when not at a limit, as in the reference.

This software interlock cannot see mounts outside Quantum, and cannot replace a hardware limit (SRS O4).

### 6.2 Weather station

A reader task consumes the serial stream continuously and keeps only the latest valid packet with its arrival time, so nothing backs up. Validation: header `!!`, exact length, hexadecimal fields, terminator. Temperatures are decoded as signed 16-bit (to be confirmed, SRS O1). Each poll publishes the latest packet; if it is older than 30 s, all parameters become `Unknown` and status Alert. Limits and critical parameters are as in `HW-WX-060`.

### 6.3 Rain sensor

On opening, wait for the Arduino to reset, then discard input. Each poll: discard input, send `S#`, wait 2 s, wait 2 s more, read to `#` with a 3 s timeout. The waits are asynchronous. Only `safe` yields safe; `notsafe` yields rain; anything else yields Alert. A failed query never leaves the earlier value presented as current.

---

## 7. Server Chaining (Phase 2 and later) and Manager

Chaining uses `quantum-indi` in client mode to present a remote server's devices through the same Router, as a driver session without a process. 

The manager (`manager/`, Python and Flask) is a client of the REST API only, and starts the `quantum` program itself. It asks `quantum --list-drivers` what is installed. It listens on 127.0.0.1, rejects other host names, and requires a per-run key, sent only to its own page, on every request to its interface; the server's token never reaches the browser.

---

## 8. Security

- Client, link and API listeners default to loopback. `--bind` affects the client listener only, and logs a warning.
- API and link tokens are separate, and are redacted from logs.
- Requests carrying a browser `Origin` header are refused by the API and link listeners.
- All input is size-limited. The protocol parsers are fuzz-tested.
- Driver names from the API or control pipe are looked up in the registry, never used as paths (ADR-007).

---

## 9. Build, Packaging and Release

- **CI:** build, tests, lint and licence check on Windows x86-64, Linux x86-64, Linux ARM64 and macOS.
- **Runtime:** the Windows C runtime is linked statically; Linux releases are built on the oldest supported distribution.
- **Windows:** a `.zip` with a manifest (the form the Galileo plugin installs into `%LOCALAPPDATA%\Quantum\app`), and a per-user installer with the same contents. Both include `drivers.xml`, generated from the driver registry, the Tycho-2 data and licence texts.
- **Linux:** archive and package. **macOS:** signed, notarized installer.
- A release produces the package, its SHA-256, a build record and an index entry. Publishing is a separate manual step (`GAL-090`).

---

## 10. Test Strategy

| Level | What |
|---|---|
| Unit | Model validation, parsers, decoders, state machines |
| Component | Drivers with `FakeTransport` and the test harness; server with fake drivers and clients |
| Conformance | Recorded sessions from the reference server and simulators, compared ignoring timestamps |
| System | Server with all drivers; supervisor fault injection; 12-hour soak |
| Manual | Named clients; installation on a clean Windows PC; ZWO camera and filter wheel (`scripts/zwo_check.py`) |

---

## 11. Phase 0 Checks

1. KStars, PHD2, CCDciel and Galileo connect over TCP alone (SRS O2).
2. What the Galileo plugin reads from the driver XML (SRS O2).
3. Plate solving of rendered Tycho-2 images at the intended focal lengths (SRS O3).
4. Containment of driver processes on macOS.
5. The Argent station's negative-temperature encoding (SRS O1).
