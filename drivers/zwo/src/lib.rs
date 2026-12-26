//! Drivers for ZWO ASI cameras and EFW filter wheels, built on ZWO's own libraries. Property
//! names follow INDI's `indi_asi_ccd` and `indi_asi_wheel`.

pub mod camera;
pub mod fake;
pub mod sdk;
pub mod wheel;

/// Set `QUANTUM_ZWO_FAKE=1` to run the drivers against a simulated SDK, with no hardware.
pub fn simulated() -> bool {
    std::env::var_os("QUANTUM_ZWO_FAKE").is_some_and(|v| v == "1")
}
