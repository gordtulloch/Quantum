# Quantum — RTM (Requirements Traceability Matrix)

| | |
|---|---|
| **Project** | Quantum — a cross-platform, INDI-compatible device server written in Rust |
| **Document** | RTM (Requirements Traceability Matrix), v0.1, draft |
| **Status** | Draft — for review. Statuses are not yet tracked here; Phase 0 results are in the README |
| **Date** | 2026-12-25 |
| **Upstream documents** | [PSD](PSD.md), [SRS](SRS.md), [SDD](SDD.md) |

---

Each SRS requirement maps to its design section, component, verification method and test case. A test case ID is `TC-` followed by the requirement ID. **Status:** Not started, Written, Passing or Failing.

**Methods:** Test (automated), Demonstration (performed manually, result recorded), Inspection (review of an artefact).

## Matrix

| Requirement | Priority | SDD section | Component | Method | Test case | Status |
|---|---|---|---|---|---|---|
| `INDI-010` | MVP | 4.2 | `quantum-indi` | Test | `TC-INDI-010` | Not started |
| `INDI-020` | MVP | 4.2 | `quantum-indi` | Test | `TC-INDI-020` | Not started |
| `INDI-030` | MVP | 4.2 | `quantum-indi` | Test | `TC-INDI-030` | Not started |
| `INDI-040` | MVP | 4.2 | `quantum-indi` | Test | `TC-INDI-040` | Not started |
| `INDI-050` | MVP | 4.2 | `quantum-indi` | Test | `TC-INDI-050` | Not started |
| `INDI-060` | MVP | 4.2 | `quantum-indi` | Test | `TC-INDI-060` | Not started |
| `INDI-070` | MVP | 4.2 | `quantum-indi` | Test | `TC-INDI-070` | Not started |
| `INDI-080` | MVP | 4.2 | `quantum-indi` | Test | `TC-INDI-080` | Not started |
| `INDI-090` | MVP | 4.2 | `quantum-indi` | Test | `TC-INDI-090` | Not started |
| `INDI-100` | MVP | 4.2 | `quantum-indi` | Test | `TC-INDI-100` | Not started |
| `INDI-110` | MVP | 4.2 | `quantum-indi` | Test | `TC-INDI-110` | Not started |
| `MODEL-010` | MVP | 4.1 | `quantum-model` | Test | `TC-MODEL-010` | Not started |
| `MODEL-020` | MVP | 4.1 | `quantum-model` | Test | `TC-MODEL-020` | Not started |
| `MODEL-030` | MVP | 4.1 | `quantum-model` | Test | `TC-MODEL-030` | Not started |
| `MODEL-040` | MVP | 4.1 | `quantum-model` | Test | `TC-MODEL-040` | Not started |
| `MODEL-050` | MVP | 4.1 | `quantum-model` | Test | `TC-MODEL-050` | Not started |
| `MODEL-060` | MVP | 4.1 | `quantum-model` | Test | `TC-MODEL-060` | Not started |
| `MODEL-070` | MVP | 4.1 | `quantum-model` | Test | `TC-MODEL-070` | Not started |
| `LINK-010` | MVP | 4.3 | `quantum-link` | Test | `TC-LINK-010` | Not started |
| `LINK-020` | MVP | 4.3 | `quantum-link` | Test | `TC-LINK-020` | Not started |
| `LINK-030` | MVP | 4.3 | `quantum-link` | Test | `TC-LINK-030` | Not started |
| `LINK-040` | MVP | 4.3, 4.4 | `quantum-link` | Test | `TC-LINK-040` | Not started |
| `LINK-050` | MVP | 4.3, 8 | `quantum-link` | Test | `TC-LINK-050` | Not started |
| `LINK-060` | MVP | 4.3 | `quantum-link` | Test | `TC-LINK-060` | Not started |
| `LINK-070` | MVP | 4.3 | `quantum-link` | Inspection, Test | `TC-LINK-070` | Not started |
| `LINK-080` | MVP | 3.3 | `quantum-link` | Test | `TC-LINK-080` | Not started |
| `SUP-010` | MVP | 4.4 | `quantum-server` | Test | `TC-SUP-010` | Not started |
| `SUP-020` | MVP | 4.4 | `quantum-server` | Test | `TC-SUP-020` | Not started |
| `SUP-030` | MVP | 4.4 | `quantum-server` | Test | `TC-SUP-030` | Not started |
| `SUP-040` | MVP | 4.4 | `quantum-server` | Test | `TC-SUP-040` | Not started |
| `SUP-050` | MVP | 4.4 | `quantum-server` | Test | `TC-SUP-050` | Not started |
| `SUP-060` | MVP | 4.4 | `quantum-server` | Test | `TC-SUP-060` | Not started |
| `SNOOP-010` | MVP | 4.5 | `quantum-server` | Test | `TC-SNOOP-010` | Not started |
| `SNOOP-020` | MVP | 4.5 | `quantum-server` | Test | `TC-SNOOP-020` | Not started |
| `SNOOP-030` | MVP | 4.5 | `quantum-server` | Test | `TC-SNOOP-030` | Not started |
| `SDK-010` | MVP | 4.6 | `quantum-driver` | Test | `TC-SDK-010` | Not started |
| `SDK-020` | MVP | 4.6 | `quantum-driver` | Test | `TC-SDK-020` | Not started |
| `SDK-030` | MVP | 4.6 | `quantum-driver` | Test | `TC-SDK-030` | Not started |
| `SDK-040` | MVP | 4.6 | `quantum-driver` | Test | `TC-SDK-040` | Not started |
| `SDK-050` | MVP | 4.6 | `quantum-driver` | Test | `TC-SDK-050` | Not started |
| `SDK-060` | MVP | 4.6 | `quantum-driver` | Test | `TC-SDK-060` | Not started |
| `SIM-010` | MVP | 5.1 | Simulator drivers | Test | `TC-SIM-010` | Not started |
| `SIM-020` | MVP | 5.1 | Simulator drivers | Test | `TC-SIM-020` | Not started |
| `SIM-100` | MVP | 5.2 | Telescope simulator | Test | `TC-SIM-100` | Not started |
| `SIM-110` | MVP | 5.2 | Telescope simulator | Test | `TC-SIM-110` | Not started |
| `SIM-200` | MVP | 5.3 | Camera simulator, `quantum-sky` | Test | `TC-SIM-200` | Not started |
| `SIM-210` | MVP | 5.3 | Camera simulator, `quantum-sky` | Test | `TC-SIM-210` | Not started |
| `SIM-215` | MVP | 5.3 | Camera simulator, `quantum-sky` | Test | `TC-SIM-215` | Not started |
| `SIM-220` | MVP | 5.3 | Camera simulator, `quantum-sky` | Test | `TC-SIM-220` | Not started |
| `SIM-230` | MVP | 5.3 | Camera simulator, `quantum-sky` | Test | `TC-SIM-230` | Not started |
| `SIM-240` | MVP | 5.3 | Camera simulator, `quantum-sky` | Test | `TC-SIM-240` | Not started |
| `SIM-250` | MVP | 5.3 | Camera simulator, `quantum-sky` | Test | `TC-SIM-250` | Not started |
| `SIM-260` | MVP | 5.4 | `quantum-sky`, `quantumctl` | Test | `TC-SIM-260` | Not started |
| `SIM-270` | MVP | 5.4 | `quantum-sky`, `quantumctl` | Test | `TC-SIM-270` | Not started |
| `SIM-280` | MVP | 5.4 | `quantum-sky`, `quantumctl` | Test | `TC-SIM-280` | Not started |
| `SIM-290` | P2 | 5.4 | `quantum-sky`, `quantumctl` | Test | `TC-SIM-290` | Not started |
| `SIM-300` | MVP | 5.3 | Camera simulator, `quantum-sky` | Test | `TC-SIM-300` | Not started |
| `SIM-400` | MVP | 5.5 | Simulator drivers | Test | `TC-SIM-400` | Not started |
| `SIM-410` | MVP | 5.5 | Simulator drivers | Test | `TC-SIM-410` | Not started |
| `SIM-420` | MVP | 5.5 | Simulator drivers | Test | `TC-SIM-420` | Not started |
| `SIM-430` | MVP | 5.5 | Simulator drivers | Test | `TC-SIM-430` | Not started |
| `SIM-440` | MVP | 5.5 | Simulator drivers | Test | `TC-SIM-440` | Not started |
| `SIM-450` | MVP | 5.5 | Simulator drivers | Test | `TC-SIM-450` | Not started |
| `SIM-460` | MVP | 5.5 | Simulator drivers | Test | `TC-SIM-460` | Not started |
| `MGMT-010` | MVP | 4.7 | `quantum-server` | Test | `TC-MGMT-010` | Passing |
| `MGMT-020` | MVP | 4.7 | `quantum-server` | Test | `TC-MGMT-020` | Passing |
| `MGMT-030` | MVP | 4.7 | `quantum-server` | Test | `TC-MGMT-030` | Passing |
| `MGMT-040` | MVP | 4.7 | `quantum-server` | Test | `TC-MGMT-040` | Passing |
| `MGMT-050` | MVP | 4.7 | `quantum-server` | Test | `TC-MGMT-050` | Passing |
| `MGMT-060` | MVP | 4.7 | `quantum-server` | Test | `TC-MGMT-060` | Passing |
| `MGMT-070` | MVP | 4.7 | `quantum-server` | Inspection | `TC-MGMT-070` | Written |
| `MGMT-080` | MVP | 3.1, 4.7 | `quantumctl` | Test | `TC-MGMT-080` | Not started |
| `MGMT-090` | MVP | 4.7 | `quantum-server`, `quantumctl` | Test | `TC-MGMT-090` | Not started |
| `CLI-010` | MVP | 4.7 | `quantum-server` | Test | `TC-CLI-010` | Not started |
| `CLI-020` | MVP | 4.7 | `quantum-server` | Test | `TC-CLI-020` | Not started |
| `CLI-030` | MVP | 4.7 | `quantum-server` | Test | `TC-CLI-030` | Not started |
| `CLI-040` | MVP | 4.7 | `quantum-server` | Test | `TC-CLI-040` | Not started |
| `CLI-050` | MVP | 4.7 | `quantum-server` | Test | `TC-CLI-050` | Not started |
| `CLI-060` | MVP | 4.7 | `quantum-server` | Test | `TC-CLI-060` | Not started |
| `CLI-070` | MVP | 4.7, 8 | `quantum-server` | Test | `TC-CLI-070` | Not started |
| `CLI-080` | MVP | 4.7 | `quantum-server` | Test | `TC-CLI-080` | Not started |
| `GAL-010` | MVP | 9 | Packaging | Inspection | `TC-GAL-010` | Not started |
| `GAL-020` | MVP | 9 | Packaging | Demonstration | `TC-GAL-020` | Not started |
| `GAL-030` | MVP | 9 | Packaging | Test | `TC-GAL-030` | Not started |
| `GAL-040` | MVP | 9 | Packaging, driver registry | Test | `TC-GAL-040` | Not started |
| `GAL-050` | MVP | 4.7 | `quantum-server` | Test | `TC-GAL-050` | Not started |
| `GAL-060` | MVP | 4.7 | `quantum-server` | Test | `TC-GAL-060` | Passing |
| `GAL-070` | MVP | 4.7 | `quantum-server` | Test | `TC-GAL-070` | Passing |
| `GAL-080` | MVP | 4.7 | `quantum-server` | Test | `TC-GAL-080` | Passing |
| `GAL-090` | MVP | 9 | Packaging | Inspection | `TC-GAL-090` | Not started |
| `HW-010` | MVP | 6 | Hardware drivers, `quantum-driver` | Test, Demonstration | `TC-HW-010` | Not started |
| `HW-020` | MVP | 6 | Hardware drivers, `quantum-driver` | Test, Demonstration | `TC-HW-020` | Not started |
| `HW-030` | MVP | 6 | Hardware drivers, `quantum-driver` | Test, Demonstration | `TC-HW-030` | Not started |
| `HW-040` | MVP | 6 | Hardware drivers, `quantum-driver` | Test, Demonstration | `TC-HW-040` | Not started |
| `HW-050` | MVP | 6 | Hardware drivers, `quantum-driver` | Test, Demonstration | `TC-HW-050` | Not started |
| `HW-ZC-010` | MVP | 6.0 | `indi_asi_ccd` | Test, Demonstration | `TC-HW-ZC-010` | Passing (simulated SDK) |
| `HW-ZC-020` | MVP | 6.0 | `indi_asi_ccd` | Test, Demonstration | `TC-HW-ZC-020` | Passing (simulated SDK) |
| `HW-ZC-030` | MVP | 6.0 | `indi_asi_ccd` | Test, Demonstration | `TC-HW-ZC-030` | Passing (simulated SDK) |
| `HW-ZC-040` | MVP | 6.0 | `indi_asi_ccd` | Test, Demonstration | `TC-HW-ZC-040` | Passing (simulated SDK) |
| `HW-ZC-050` | MVP | 6.0 | `indi_asi_ccd` | Test, Demonstration | `TC-HW-ZC-050` | Passing (simulated SDK) |
| `HW-ZC-060` | MVP | 6.0 | `indi_asi_ccd` | Test, Demonstration | `TC-HW-ZC-060` | Written |
| `HW-ZC-070` | MVP | 6.0 | `indi_asi_ccd` | Test, Demonstration | `TC-HW-ZC-070` | Passing (simulated SDK) |
| `HW-ZW-010` | MVP | 6.0 | `indi_asi_wheel` | Test, Demonstration | `TC-HW-ZW-010` | Passing (simulated SDK) |
| `HW-ZW-020` | MVP | 6.0 | `indi_asi_wheel` | Test, Demonstration | `TC-HW-ZW-020` | Passing (simulated SDK) |
| `HW-ZW-030` | MVP | 6.0 | `indi_asi_wheel` | Test, Demonstration | `TC-HW-ZW-030` | Written |
| `HW-RF-010` | Deferred | 6.1 | `indi_rolloffino` | Test, Demonstration | `TC-HW-RF-010` | Not started |
| `HW-RF-020` | Deferred | 6.1 | `indi_rolloffino` | Test, Demonstration | `TC-HW-RF-020` | Not started |
| `HW-RF-030` | Deferred | 6.1 | `indi_rolloffino` | Test, Demonstration | `TC-HW-RF-030` | Not started |
| `HW-RF-040` | Deferred | 6.1 | `indi_rolloffino` | Test, Demonstration | `TC-HW-RF-040` | Not started |
| `HW-RF-050` | Deferred | 6.1 | `indi_rolloffino` | Test, Demonstration | `TC-HW-RF-050` | Not started |
| `HW-RF-060` | Deferred | 6.1 | `indi_rolloffino` | Test, Demonstration | `TC-HW-RF-060` | Not started |
| `HW-RF-070` | Deferred | 6.1 | `indi_rolloffino` | Test, Demonstration | `TC-HW-RF-070` | Not started |
| `HW-RF-080` | Deferred | 6.1 | `indi_rolloffino` | Test, Demonstration | `TC-HW-RF-080` | Not started |
| `HW-RF-090` | Deferred | 6.1 | `indi_rolloffino` | Test, Demonstration | `TC-HW-RF-090` | Not started |
| `HW-RF-100` | Deferred | 6.1 | `indi_rolloffino` | Test, Demonstration | `TC-HW-RF-100` | Not started |
| `HW-RF-110` | Deferred | 6.1 | `indi_rolloffino` | Test, Demonstration | `TC-HW-RF-110` | Not started |
| `HW-WX-010` | Deferred | 6.2 | `indi_argentweather` | Test, Demonstration | `TC-HW-WX-010` | Not started |
| `HW-WX-020` | Deferred | 6.2 | `indi_argentweather` | Test, Demonstration | `TC-HW-WX-020` | Not started |
| `HW-WX-030` | Deferred | 6.2 | `indi_argentweather` | Test, Demonstration | `TC-HW-WX-030` | Not started |
| `HW-WX-040` | Deferred | 6.2 | `indi_argentweather` | Test, Demonstration | `TC-HW-WX-040` | Not started |
| `HW-WX-050` | Deferred | 6.2 | `indi_argentweather` | Test, Demonstration | `TC-HW-WX-050` | Not started |
| `HW-WX-060` | Deferred | 6.2 | `indi_argentweather` | Test, Demonstration | `TC-HW-WX-060` | Not started |
| `HW-WX-070` | Deferred | 6.2 | `indi_argentweather` | Test, Demonstration | `TC-HW-WX-070` | Not started |
| `HW-RN-010` | Deferred | 6.3 | `indi_hydreon_rg11` | Test, Demonstration | `TC-HW-RN-010` | Not started |
| `HW-RN-020` | Deferred | 6.3 | `indi_hydreon_rg11` | Test, Demonstration | `TC-HW-RN-020` | Not started |
| `HW-RN-030` | Deferred | 6.3 | `indi_hydreon_rg11` | Test, Demonstration | `TC-HW-RN-030` | Not started |
| `HW-RN-040` | Deferred | 6.3 | `indi_hydreon_rg11` | Test, Demonstration | `TC-HW-RN-040` | Not started |
| `HW-RN-050` | Deferred | 6.3 | `indi_hydreon_rg11` | Test, Demonstration | `TC-HW-RN-050` | Not started |
| `CHAIN-010` | P2 | 7 | `quantum-indi`, `quantum-server` | Test | `TC-CHAIN-010` | Not started |
| `CHAIN-020` | P2 | 7 | `quantum-indi`, `quantum-server` | Test | `TC-CHAIN-020` | Not started |
| `UI-010` | MVP | 7 | `manager` | Test | `TC-UI-010` | Passing |
| `UI-020` | MVP | 7 | `manager` | Test | `TC-UI-020` | Passing |
| `UI-030` | MVP | 7 | `manager` | Test | `TC-UI-030` | Passing |
| `UI-040` | MVP | 7 | `manager` | Test | `TC-UI-040` | Passing |
| `NFR-COMPAT-010` | MVP | 10, 11 | All | Demonstration | `TC-NFR-COMPAT-010` | Not started |
| `NFR-COMPAT-020` | MVP | 5.1, 10 | Test suite | Test | `TC-NFR-COMPAT-020` | Not started |
| `NFR-PERF-010` | MVP | 4.2 | `quantum-indi` | Test | `TC-NFR-PERF-010` | Not started |
| `NFR-PERF-020` | MVP | 10 | All | Test | `TC-NFR-PERF-020` | Not started |
| `NFR-REL-010` | MVP | 10 | All | Test | `TC-NFR-REL-010` | Not started |
| `NFR-REL-020` | MVP | 4.2 | `quantum-indi` | Test | `TC-NFR-REL-020` | Not started |
| `NFR-REL-030` | MVP | 6, 10 | ZWO drivers | Demonstration | `TC-NFR-REL-030` | Not started |
| `NFR-PORT-010` | MVP | 9 | CI | Inspection | `TC-NFR-PORT-010` | Not started |
| `NFR-PORT-020` | MVP | 4.8, 9 | `quantum-platform` | Test | `TC-NFR-PORT-020` | Not started |
| `NFR-SEC-010` | MVP | 8 | `quantum-server` | Test | `TC-NFR-SEC-010` | Not started |
| `NFR-SEC-020` | MVP | 4.7, 8 | `quantum-server` | Test | `TC-NFR-SEC-020` | Not started |
| `NFR-SEC-030` | MVP | 4.2, 8 | `quantum-indi`, `quantum-link` | Test | `TC-NFR-SEC-030` | Not started |
| `NFR-INSTALL-010` | MVP | 9 | Packaging | Test | `TC-NFR-INSTALL-010` | Not started |
| `NFR-INSTALL-020` | MVP | 9 | Packaging | Inspection, Demonstration | `TC-NFR-INSTALL-020` | Not started |
| `NFR-LIC-010` | MVP | 3.2, 9 | CI, packaging | Inspection | `TC-NFR-LIC-010` | Not started |

## Coverage

| Priority | Requirements |
|---|---|
| MVP | 123 |
| P2 | 3 |
| Deferred | 23 |
| **Total** | **149** |

Every SRS requirement appears once. Regenerate or update this table whenever the SRS changes.
