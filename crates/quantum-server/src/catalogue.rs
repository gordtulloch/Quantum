//! The drivers Quantum provides. A driver is offered only if its program is installed beside
//! the server.

pub struct Entry {
    pub name: &'static str,
    pub label: &'static str,
    /// The heading INDI's clients list it under.
    pub group: &'static str,
}

const fn entry(name: &'static str, label: &'static str, group: &'static str) -> Entry {
    Entry { name, label, group }
}

pub const DRIVERS: [Entry; 12] = [
    entry("indi_simulator_telescope", "Telescope Simulator", "Telescopes"),
    entry("indi_asi_ccd", "ZWO ASI Camera", "CCDs"),
    entry("indi_simulator_ccd", "CCD Simulator", "CCDs"),
    entry("indi_simulator_guide", "Guide Simulator", "CCDs"),
    entry("indi_asi_wheel", "ZWO EFW Filter Wheel", "Filter Wheels"),
    entry("indi_simulator_wheel", "Filter Simulator", "Filter Wheels"),
    entry("indi_simulator_focus", "Focuser Simulator", "Focusers"),
    entry("indi_simulator_rotator", "Rotator Simulator", "Rotators"),
    entry("indi_simulator_dome", "Dome Simulator", "Domes"),
    entry("indi_simulator_weather", "Weather Simulator", "Weather"),
    entry("indi_simulator_gps", "GPS Simulator", "Auxiliary"),
    entry("indi_simulator_lightpanel", "Light Panel Simulator", "Auxiliary"),
];

/// The drivers whose programs are installed.
pub fn installed() -> Vec<serde_json::Value> {
    DRIVERS
        .iter()
        .filter(|d| crate::drivers::resolve(d.name).is_ok())
        .map(|d| serde_json::json!({ "name": d.name, "label": d.label, "group": d.group }))
        .collect()
}

pub fn label(name: &str) -> &str {
    DRIVERS.iter().find(|d| d.name == name).map_or(name, |d| d.label)
}
