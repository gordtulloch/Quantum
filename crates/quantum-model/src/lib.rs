//! Protocol-neutral device model (SDD 4.1). Knows neither INDI XML nor the driver protocol.

use serde::{Deserialize, Serialize};

/// INDI device-interface bit flags, published in `DRIVER_INFO`.
pub mod interface {
    pub const TELESCOPE: u32 = 1 << 0;
    pub const CCD: u32 = 1 << 1;
    pub const GUIDER: u32 = 1 << 2;
    pub const FOCUSER: u32 = 1 << 3;
    pub const FILTER: u32 = 1 << 4;
    pub const DOME: u32 = 1 << 5;
    pub const GPS: u32 = 1 << 6;
    pub const WEATHER: u32 = 1 << 7;
    pub const LIGHTBOX: u32 = 1 << 10;
    pub const ROTATOR: u32 = 1 << 12;
    pub const AUX: u32 = 1 << 15;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum State {
    #[default]
    Idle,
    Ok,
    Busy,
    Alert,
}

impl State {
    pub fn parse(s: &str) -> Option<State> {
        [State::Idle, State::Ok, State::Busy, State::Alert].into_iter().find(|v| v.as_str() == s)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            State::Idle => "Idle",
            State::Ok => "Ok",
            State::Busy => "Busy",
            State::Alert => "Alert",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Perm {
    ReadOnly,
    WriteOnly,
    ReadWrite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rule {
    OneOfMany,
    AtMostOne,
    AnyOfMany,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextElement {
    pub name: String,
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NumberElement {
    pub name: String,
    pub label: String,
    pub format: String,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SwitchElement {
    pub name: String,
    pub label: String,
    pub on: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlobElement {
    pub name: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Text(Vec<TextElement>),
    Number(Vec<NumberElement>),
    Switch { rule: Rule, elements: Vec<SwitchElement> },
    Blob(Vec<BlobElement>),
    /// Status indicators. Always read-only; their values travel as state names.
    Light(Vec<LightElement>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LightElement {
    pub name: String,
    pub label: String,
    pub state: State,
}

/// A new element value, from a client write or a driver update.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Number(f64),
    Switch(bool),
    Text(String),
}

pub type Values = Vec<(String, Value)>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Property {
    pub device: String,
    pub name: String,
    pub label: String,
    pub group: String,
    pub state: State,
    pub perm: Perm,
    pub timeout: f64,
    pub kind: Kind,
}

impl Property {
    fn new(device: &str, name: &str, perm: Perm, kind: Kind) -> Self {
        Property {
            device: device.into(),
            name: name.into(),
            label: name.into(),
            group: "Main Control".into(),
            state: State::Idle,
            perm,
            timeout: 60.0,
            kind,
        }
    }

    pub fn text(device: &str, name: &str, perm: Perm, elements: &[(&str, &str)]) -> Self {
        let elements = elements
            .iter()
            .map(|(n, v)| TextElement { name: (*n).into(), label: (*n).into(), value: (*v).into() })
            .collect();
        Self::new(device, name, perm, Kind::Text(elements))
    }

    /// Elements are `(name, format, min, max, value)`.
    pub fn number(device: &str, name: &str, perm: Perm, elements: &[(&str, &str, f64, f64, f64)]) -> Self {
        let elements = elements
            .iter()
            .map(|&(n, format, min, max, value)| NumberElement {
                name: n.into(),
                label: n.into(),
                format: format.into(),
                min,
                max,
                step: 0.0,
                value,
            })
            .collect();
        Self::new(device, name, perm, Kind::Number(elements))
    }

    pub fn switch(device: &str, name: &str, perm: Perm, rule: Rule, elements: &[(&str, bool)]) -> Self {
        let elements = elements
            .iter()
            .map(|&(n, on)| SwitchElement { name: n.into(), label: n.into(), on })
            .collect();
        Self::new(device, name, perm, Kind::Switch { rule, elements })
    }

    pub fn light(device: &str, name: &str, elements: &[(&str, State)]) -> Self {
        let elements = elements
            .iter()
            .map(|&(n, state)| LightElement { name: n.into(), label: n.into(), state })
            .collect();
        Self::new(device, name, Perm::ReadOnly, Kind::Light(elements))
    }

    pub fn text_value(&self, element: &str) -> Option<&str> {
        match &self.kind {
            Kind::Text(e) => e.iter().find(|e| e.name == element).map(|e| e.value.as_str()),
            _ => None,
        }
    }

    pub fn blob(device: &str, name: &str, elements: &[&str]) -> Self {
        let elements = elements.iter().map(|n| BlobElement { name: (*n).into(), label: (*n).into() }).collect();
        Self::new(device, name, Perm::ReadOnly, Kind::Blob(elements))
    }

    pub fn number_value(&self, element: &str) -> Option<f64> {
        match &self.kind {
            Kind::Number(e) => e.iter().find(|e| e.name == element).map(|e| e.value),
            _ => None,
        }
    }

    pub fn is_on(&self, element: &str) -> bool {
        matches!(&self.kind, Kind::Switch { elements, .. } if elements.iter().any(|e| e.name == element && e.on))
    }

    /// Check a client write against permission, element names, types, limits and switch rule.
    pub fn validate(&self, values: &Values) -> Result<(), String> {
        if self.perm == Perm::ReadOnly {
            return Err(format!("{} is read-only", self.name));
        }
        for (name, value) in values {
            match (&self.kind, value) {
                (Kind::Number(e), Value::Number(v)) => {
                    let e = e.iter().find(|e| &e.name == name).ok_or_else(|| self.unknown(name))?;
                    // INDI convention: min == max means "no limits".
                    if !v.is_finite() || (e.min < e.max && (*v < e.min || *v > e.max)) {
                        return Err(format!("{}.{name}: {v} is outside {}..{}", self.name, e.min, e.max));
                    }
                }
                (Kind::Switch { elements, .. }, Value::Switch(_)) => {
                    elements.iter().find(|e| &e.name == name).ok_or_else(|| self.unknown(name))?;
                }
                (Kind::Text(e), Value::Text(_)) => {
                    e.iter().find(|e| &e.name == name).ok_or_else(|| self.unknown(name))?;
                }
                _ => return Err(format!("{}.{name}: wrong value type", self.name)),
            }
        }
        if let Kind::Switch { rule, .. } = &self.kind {
            let on = values.iter().filter(|(_, v)| *v == Value::Switch(true)).count();
            if *rule != Rule::AnyOfMany && on > 1 {
                return Err(format!("{}: only one switch may be on", self.name));
            }
        }
        Ok(())
    }

    fn unknown(&self, element: &str) -> String {
        format!("{} has no element {element}", self.name)
    }

    /// Apply new values. Turning a switch on turns the others off unless the rule allows many.
    pub fn apply(&mut self, values: &Values) {
        for (name, value) in values {
            match (&mut self.kind, value) {
                (Kind::Number(e), Value::Number(v)) => {
                    if let Some(e) = e.iter_mut().find(|e| &e.name == name) {
                        e.value = *v;
                    }
                }
                (Kind::Text(e), Value::Text(v)) => {
                    if let Some(e) = e.iter_mut().find(|e| &e.name == name) {
                        e.value = v.clone();
                    }
                }
                (Kind::Light(e), Value::Text(v)) => {
                    if let (Some(e), Some(state)) = (e.iter_mut().find(|e| &e.name == name), State::parse(v)) {
                        e.state = state;
                    }
                }
                (Kind::Switch { rule, elements }, Value::Switch(v)) => {
                    if *v && *rule != Rule::AnyOfMany {
                        elements.iter_mut().for_each(|e| e.on = false);
                    }
                    if let Some(e) = elements.iter_mut().find(|e| &e.name == name) {
                        e.on = *v;
                    }
                }
                _ => {}
            }
        }
    }

    /// All current values, in element order.
    pub fn values(&self) -> Values {
        match &self.kind {
            Kind::Text(e) => e.iter().map(|e| (e.name.clone(), Value::Text(e.value.clone()))).collect(),
            Kind::Number(e) => e.iter().map(|e| (e.name.clone(), Value::Number(e.value))).collect(),
            Kind::Switch { elements, .. } => {
                elements.iter().map(|e| (e.name.clone(), Value::Switch(e.on))).collect()
            }
            Kind::Blob(_) => Vec::new(),
            Kind::Light(e) => e.iter().map(|e| (e.name.clone(), Value::Text(e.state.as_str().into()))).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_bad_writes() {
        let p = Property::number("d", "N", Perm::ReadWrite, &[("A", "%g", 0.0, 10.0, 1.0)]);
        assert!(p.validate(&vec![("A".into(), Value::Number(5.0))]).is_ok());
        assert!(p.validate(&vec![("A".into(), Value::Number(11.0))]).is_err());
        assert!(p.validate(&vec![("B".into(), Value::Number(1.0))]).is_err());
        assert!(p.validate(&vec![("A".into(), Value::Switch(true))]).is_err());
        let ro = Property::number("d", "N", Perm::ReadOnly, &[("A", "%g", 0.0, 10.0, 1.0)]);
        assert!(ro.validate(&vec![("A".into(), Value::Number(5.0))]).is_err());
    }

    #[test]
    fn one_of_many_switches_exclude_each_other() {
        let mut p = Property::switch("d", "S", Perm::ReadWrite, Rule::OneOfMany, &[("A", true), ("B", false)]);
        p.apply(&vec![("B".into(), Value::Switch(true))]);
        assert!(!p.is_on("A") && p.is_on("B"));
    }
}
