//! ZWO EFW filter wheel.

use crate::sdk::{self, Wheels};
use quantum_driver::*;
use std::ffi::c_int;

pub struct Efw {
    sdk: Box<dyn Wheels>,
    name: &'static str,
    id: Option<c_int>,
    slots: c_int,
    /// Waiting for the wheel to stop.
    moving: bool,
}

pub fn device_name(simulated: bool) -> &'static str {
    if simulated { "ZWO EFW (simulated)" } else { "ZWO EFW" }
}

impl Efw {
    pub fn new(sdk: Box<dyn Wheels>, name: &'static str) -> Self {
        Efw { sdk, name, id: None, slots: 0, moving: false }
    }
}

impl Device for Efw {
    fn name(&self) -> &'static str {
        self.name
    }

    fn exec(&self) -> &'static str {
        "indi_asi_wheel"
    }

    fn interface(&self) -> u32 {
        interface::FILTER
    }

    fn open(&mut self) -> std::result::Result<(), String> {
        let id = *self.sdk.list().first().ok_or("no ZWO filter wheel found; check the cable")?;
        self.sdk.open(id).map_err(|e| format!("cannot open the filter wheel (ZWO error {e})"))?;
        // The wheel counts its slots just after opening, and says it is moving meanwhile.
        for _ in 0..100 {
            match self.sdk.info(id) {
                Ok(info) if info.slots > 0 => {
                    (self.id, self.slots) = (Some(id), info.slots);
                    return Ok(());
                }
                Ok(_) | Err(sdk::EFW_ERROR_MOVING) => std::thread::sleep(std::time::Duration::from_millis(100)),
                Err(e) => {
                    self.sdk.close(id);
                    return Err(format!("cannot read the filter wheel (ZWO error {e})"));
                }
            }
        }
        self.sdk.close(id);
        Err("the filter wheel did not report its slots".into())
    }

    fn connect(&mut self, ctx: &mut Ctx) {
        let (d, Some(id)) = (self.name, self.id) else { return };
        // Reading the position moves nothing.
        let position = self.sdk.position(id).unwrap_or(-1);
        self.moving = position < 0;
        let slot = f64::from(position.max(0) + 1);
        ctx.define(Property::number(d, "FILTER_SLOT", Perm::ReadWrite, &[("FILTER_SLOT_VALUE", "%.f", 1.0, f64::from(self.slots), slot)]));
        let names: Vec<(String, String)> = (1..=self.slots).map(|i| (format!("FILTER_SLOT_NAME_{i}"), format!("Filter {i}"))).collect();
        let elements: Vec<(&str, &str)> = names.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
        ctx.define(Property::text(d, "FILTER_NAME", Perm::ReadWrite, &elements));
        ctx.define(Property::switch(d, "FILTER_CALIBRATION", Perm::ReadWrite, Rule::AtMostOne, &[("FILTER_CALIBRATE", false)]));
        ctx.define(Property::switch(d, "FILTER_UNIDIRECTIONAL_MOTION", Perm::ReadWrite, Rule::OneOfMany,
            &[("INDI_ENABLED", false), ("INDI_DISABLED", true)]));
        ctx.message(d, format!("Filter wheel connected, {} slots, ZWO SDK {}", self.slots, self.sdk.version()));
    }

    fn disconnect(&mut self, _ctx: &mut Ctx) {
        if let Some(id) = self.id.take() {
            self.sdk.close(id);
        }
        self.moving = false;
    }

    fn saved(&self) -> &'static [&'static str] {
        &["FILTER_NAME", "FILTER_UNIDIRECTIONAL_MOTION"]
    }

    fn write(&mut self, ctx: &mut Ctx, property: &str, values: &Values) {
        let (d, Some(id)) = (self.name, self.id) else { return };
        let result = match property {
            "FILTER_SLOT" => {
                let Some(slot) = values.number("FILTER_SLOT_VALUE") else { return };
                let now = ctx.number(d, property, "FILTER_SLOT_VALUE");
                self.sdk.set_position(id, slot.round() as c_int - 1).map(|()| {
                    self.moving = true;
                    ctx.set_numbers(d, property, State::Busy, &[("FILTER_SLOT_VALUE", now)]);
                })
            }
            "FILTER_CALIBRATION" => self.sdk.calibrate(id).map(|()| {
                self.moving = true;
                ctx.set_switches(d, property, State::Busy, &[("FILTER_CALIBRATE", false)]);
            }),
            "FILTER_UNIDIRECTIONAL_MOTION" => self
                .sdk
                .set_unidirectional(id, values.on("INDI_ENABLED"))
                .map(|()| ctx.update(d, property, State::Ok, values)),
            _ => {
                ctx.update(d, property, State::Ok, values);
                Ok(())
            }
        };
        if let Err(e) = result {
            ctx.message(d, format!("[ERROR] The filter wheel refused (ZWO error {e})"));
            let now = ctx.get(d, property).map(Property::values).unwrap_or_default();
            ctx.update(d, property, State::Alert, &now);
        }
    }

    fn tick(&mut self, ctx: &mut Ctx, _dt: f64) {
        let (d, Some(id), true) = (self.name, self.id, self.moving) else { return };
        match self.sdk.position(id) {
            Ok(position) if position >= 0 => {
                self.moving = false;
                ctx.set_numbers(d, "FILTER_SLOT", State::Ok, &[("FILTER_SLOT_VALUE", f64::from(position + 1))]);
                ctx.set_switches(d, "FILTER_CALIBRATION", State::Ok, &[("FILTER_CALIBRATE", false)]);
            }
            Ok(_) => {}
            Err(e) => {
                self.moving = false;
                let slot = ctx.number(d, "FILTER_SLOT", "FILTER_SLOT_VALUE");
                ctx.set_numbers(d, "FILTER_SLOT", State::Alert, &[("FILTER_SLOT_VALUE", slot)]);
                ctx.message(d, format!("[ERROR] Lost contact with the filter wheel (ZWO error {e})"));
                if e == sdk::EFW_ERROR_REMOVED {
                    ctx.message(d, "[ERROR] Reconnect the filter wheel, then disconnect and connect");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeWheels;

    #[test]
    fn moves_and_reports_when_it_arrives() {
        let name = device_name(true);
        let mut d = Simple::new(Efw::new(Box::new(FakeWheels::default()), name));
        let mut ctx = Ctx::default();
        d.start(&mut ctx);
        d.write(&mut ctx, name, "CONNECTION", &vec![("CONNECT".into(), Value::Switch(true))]);
        assert_eq!(ctx.get(name, "FILTER_SLOT").unwrap().number_value("FILTER_SLOT_VALUE"), Some(1.0));
        d.write(&mut ctx, name, "FILTER_SLOT", &vec![("FILTER_SLOT_VALUE".into(), Value::Number(5.0))]);
        assert_eq!(ctx.get(name, "FILTER_SLOT").unwrap().state, State::Busy);
        (0..20).for_each(|_| d.tick(&mut ctx, 0.1));
        assert_eq!(ctx.get(name, "FILTER_SLOT").unwrap().state, State::Ok);
        assert_eq!(ctx.number(name, "FILTER_SLOT", "FILTER_SLOT_VALUE"), 5.0);
    }
}
