//! Dome simulator: azimuth, shutter, park and slaving to the telescope.

use crate::{approach, turn};
use quantum_driver::*;
use quantum_sky::epoch::azimuth;
use std::time::{SystemTime, UNIX_EPOCH};

const DEVICE: &str = "Dome Simulator";
/// Degrees per second.
const RATE: f64 = 10.0;
const SHUTTER_SECONDS: f64 = 5.0;

#[derive(Default)]
pub struct Dome {
    azimuth: f64,
    target: Option<f64>,
    parking: bool,
    /// Turning until told to stop: 1 clockwise, -1 counter-clockwise.
    spin: f64,
    /// Shutter opening: 0 closed, 1 open; and where it is heading.
    shutter: f64,
    shutter_target: Option<f64>,
    /// Telescope (RA hours, Dec) and site (latitude, longitude east).
    telescope: Option<(f64, f64)>,
    site: Option<(f64, f64)>,
}

impl Dome {
    fn publish(&self, ctx: &mut Ctx, state: State) {
        ctx.set_numbers(DEVICE, "ABS_DOME_POSITION", state, &[("DOME_ABSOLUTE_POSITION", self.azimuth)]);
    }

    fn parked(ctx: &Ctx) -> bool {
        ctx.is_on(DEVICE, "DOME_PARK", "PARK")
    }

    fn go(&mut self, ctx: &mut Ctx, target: f64) {
        self.spin = 0.0;
        self.target = Some(target.rem_euclid(360.0));
        self.publish(ctx, State::Busy);
    }

    fn stop(&mut self, ctx: &mut Ctx) {
        (self.target, self.spin, self.parking) = (None, 0.0, false);
        ctx.set_switches(DEVICE, "DOME_MOTION", State::Idle, &[("DOME_CW", false), ("DOME_CCW", false)]);
    }

    /// Azimuth the slit should face, if the telescope and site are known.
    fn telescope_azimuth(&self) -> Option<f64> {
        let ((ra, dec), (latitude, longitude)) = (self.telescope?, self.site?);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        Some(azimuth(ra * 15.0, dec, latitude, longitude, now))
    }
}

impl Device for Dome {
    fn name(&self) -> &'static str {
        DEVICE
    }

    fn exec(&self) -> &'static str {
        "indi_simulator_dome"
    }

    fn interface(&self) -> u32 {
        interface::DOME
    }

    fn connect(&mut self, ctx: &mut Ctx) {
        use Perm::ReadWrite as RW;
        use Rule::{AtMostOne, OneOfMany};
        ctx.define(Property::number(DEVICE, "ABS_DOME_POSITION", RW, &[("DOME_ABSOLUTE_POSITION", "%.2f", 0.0, 360.0, self.azimuth)]));
        ctx.define(Property::number(DEVICE, "REL_DOME_POSITION", RW, &[("DOME_RELATIVE_POSITION", "%.2f", -360.0, 360.0, 0.0)]));
        ctx.define(Property::switch(DEVICE, "DOME_MOTION", RW, AtMostOne, &[("DOME_CW", false), ("DOME_CCW", false)]));
        ctx.define(Property::switch(DEVICE, "DOME_ABORT_MOTION", RW, AtMostOne, &[("ABORT", false)]));
        ctx.define(Property::number(DEVICE, "DOME_SYNC", RW, &[("DOME_SYNC_VALUE", "%.2f", 0.0, 360.0, self.azimuth)]));
        let open = self.shutter >= 1.0;
        ctx.define(Property::switch(DEVICE, "DOME_SHUTTER", RW, OneOfMany, &[("SHUTTER_OPEN", open), ("SHUTTER_CLOSE", !open)]));
        ctx.define(Property::switch(DEVICE, "DOME_PARK", RW, OneOfMany, &[("PARK", false), ("UNPARK", true)]));
        ctx.define(Property::number(DEVICE, "DOME_PARK_POSITION", RW, &[("PARK_AZ", "%.2f", 0.0, 360.0, 0.0)]));
        ctx.define(Property::switch(DEVICE, "DOME_PARK_OPTION", RW, AtMostOne, &[("PARK_CURRENT", false), ("PARK_DEFAULT", false)]));
        ctx.define(Property::switch(DEVICE, "DOME_AUTOSYNC", RW, OneOfMany,
            &[("DOME_AUTOSYNC_ENABLE", false), ("DOME_AUTOSYNC_DISABLE", true)]));
        ctx.define(Property::number(DEVICE, "DOME_PARAMS", RW, &[("AUTOSYNC_THRESHOLD", "%.2f", 0.0, 45.0, 1.0)]));
        ctx.define(Property::text(DEVICE, "ACTIVE_DEVICES", RW, &[("ACTIVE_TELESCOPE", "Telescope Simulator")]));
        ctx.subscribe("Telescope Simulator", "EQUATORIAL_EOD_COORD");
        ctx.subscribe("Telescope Simulator", "GEOGRAPHIC_COORD");
    }

    fn disconnect(&mut self, ctx: &mut Ctx) {
        let mount = ctx.get(DEVICE, "ACTIVE_DEVICES").and_then(|p| p.text_value("ACTIVE_TELESCOPE")).unwrap_or_default().to_string();
        ctx.unsubscribe(&mount, "EQUATORIAL_EOD_COORD");
        ctx.unsubscribe(&mount, "GEOGRAPHIC_COORD");
        (self.target, self.spin, self.parking, self.shutter_target) = (None, 0.0, false, None);
        (self.telescope, self.site) = (None, None);
    }

    fn saved(&self) -> &'static [&'static str] {
        &["DOME_PARK_POSITION", "DOME_PARAMS", "DOME_AUTOSYNC", "ACTIVE_DEVICES"]
    }

    fn write(&mut self, ctx: &mut Ctx, property: &str, values: &Values) {
        let moves = matches!(property, "ABS_DOME_POSITION" | "REL_DOME_POSITION" | "DOME_MOTION");
        if moves && Self::parked(ctx) {
            ctx.message(DEVICE, "[WARNING] Unpark the dome before moving it");
            self.publish(ctx, State::Alert);
            return;
        }
        match property {
            "ABS_DOME_POSITION" => {
                if let Some(target) = values.number("DOME_ABSOLUTE_POSITION") {
                    self.go(ctx, target);
                }
            }
            "REL_DOME_POSITION" => {
                if let Some(offset) = values.number("DOME_RELATIVE_POSITION") {
                    ctx.update(DEVICE, property, State::Ok, values);
                    let target = self.azimuth + offset;
                    self.go(ctx, target);
                }
            }
            "DOME_MOTION" => {
                self.target = None;
                self.spin = if values.on("DOME_CW") { 1.0 } else if values.on("DOME_CCW") { -1.0 } else { 0.0 };
                ctx.update(DEVICE, property, if self.spin == 0.0 { State::Idle } else { State::Busy }, values);
                self.publish(ctx, if self.spin == 0.0 { State::Ok } else { State::Busy });
            }
            "DOME_ABORT_MOTION" => {
                self.stop(ctx);
                if !Self::parked(ctx) {
                    ctx.set_switches(DEVICE, "DOME_PARK", State::Idle, &[("PARK", false), ("UNPARK", true)]);
                }
                if self.shutter_target.take().is_some() {
                    ctx.set_switches(DEVICE, "DOME_SHUTTER", State::Alert, &[("SHUTTER_OPEN", false), ("SHUTTER_CLOSE", false)]);
                }
                self.publish(ctx, State::Idle);
                ctx.set_switches(DEVICE, property, State::Ok, &[("ABORT", false)]);
            }
            "DOME_SYNC" => {
                if let Some(value) = values.number("DOME_SYNC_VALUE") {
                    self.stop(ctx);
                    self.azimuth = value;
                    ctx.update(DEVICE, property, State::Ok, values);
                    self.publish(ctx, State::Ok);
                }
            }
            "DOME_SHUTTER" => {
                self.shutter_target = Some(if values.on("SHUTTER_OPEN") { 1.0 } else { 0.0 });
                ctx.update(DEVICE, property, State::Busy, values);
            }
            "DOME_PARK" => {
                if values.on("PARK") {
                    ctx.update(DEVICE, property, State::Busy, values);
                    let target = ctx.number(DEVICE, "DOME_PARK_POSITION", "PARK_AZ");
                    self.go(ctx, target);
                    self.parking = true;
                } else if values.on("UNPARK") {
                    self.parking = false;
                    ctx.update(DEVICE, property, State::Ok, values);
                }
            }
            "DOME_PARK_OPTION" => {
                let azimuth = if values.on("PARK_CURRENT") { self.azimuth } else { 0.0 };
                ctx.set_numbers(DEVICE, "DOME_PARK_POSITION", State::Ok, &[("PARK_AZ", azimuth)]);
                ctx.set_switches(DEVICE, property, State::Ok, &[("PARK_CURRENT", false), ("PARK_DEFAULT", false)]);
            }
            "ACTIVE_DEVICES" => {
                let old = ctx.get(DEVICE, property).and_then(|p| p.text_value("ACTIVE_TELESCOPE")).unwrap_or_default().to_string();
                ctx.unsubscribe(&old, "EQUATORIAL_EOD_COORD");
                ctx.unsubscribe(&old, "GEOGRAPHIC_COORD");
                (self.telescope, self.site) = (None, None);
                ctx.update(DEVICE, property, State::Ok, values);
                let new = ctx.get(DEVICE, property).and_then(|p| p.text_value("ACTIVE_TELESCOPE")).unwrap_or_default().to_string();
                ctx.subscribe(&new, "EQUATORIAL_EOD_COORD");
                ctx.subscribe(&new, "GEOGRAPHIC_COORD");
            }
            _ => ctx.update(DEVICE, property, State::Ok, values),
        }
    }

    fn snoop(&mut self, _ctx: &mut Ctx, p: &Property) {
        match p.name.as_str() {
            "EQUATORIAL_EOD_COORD" => self.telescope = p.number_value("RA").zip(p.number_value("DEC")),
            "GEOGRAPHIC_COORD" => self.site = p.number_value("LAT").zip(p.number_value("LONG")),
            _ => {}
        }
    }

    fn snoop_gone(&mut self, _ctx: &mut Ctx, _device: &str, property: &str) {
        match property {
            "EQUATORIAL_EOD_COORD" => self.telescope = None,
            "GEOGRAPHIC_COORD" => self.site = None,
            _ => {}
        }
    }

    fn tick(&mut self, ctx: &mut Ctx, dt: f64) {
        if let Some(target) = self.shutter_target {
            let (shutter, arrived) = approach(self.shutter, target, dt / SHUTTER_SECONDS);
            self.shutter = shutter;
            if arrived {
                self.shutter_target = None;
                let open = target >= 1.0;
                ctx.set_switches(DEVICE, "DOME_SHUTTER", State::Ok, &[("SHUTTER_OPEN", open), ("SHUTTER_CLOSE", !open)]);
            }
        }
        let slaved = ctx.is_on(DEVICE, "DOME_AUTOSYNC", "DOME_AUTOSYNC_ENABLE") && !Self::parked(ctx) && !self.parking;
        if slaved && self.target.is_none() && self.spin == 0.0 && let Some(wanted) = self.telescope_azimuth() {
            let error = ((wanted - self.azimuth + 540.0).rem_euclid(360.0) - 180.0).abs();
            if error > ctx.number(DEVICE, "DOME_PARAMS", "AUTOSYNC_THRESHOLD") {
                self.go(ctx, wanted);
            }
        }
        if self.spin != 0.0 {
            self.azimuth = (self.azimuth + self.spin * RATE * dt).rem_euclid(360.0);
            self.publish(ctx, State::Busy);
        } else if let Some(target) = self.target {
            let (azimuth, arrived) = turn(self.azimuth, target, RATE * dt);
            self.azimuth = azimuth;
            if arrived {
                self.target = None;
                if std::mem::take(&mut self.parking) {
                    ctx.set_switches(DEVICE, "DOME_PARK", State::Ok, &[("PARK", true), ("UNPARK", false)]);
                }
            }
            self.publish(ctx, if arrived { State::Ok } else { State::Busy });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::*;

    #[test]
    fn opens_parks_and_refuses_to_move_while_parked() {
        let (mut d, mut ctx) = connect(Dome::default());
        let on = |e: &'static str| (e, Value::Switch(true));
        write(&mut d, &mut ctx, DEVICE, "DOME_SHUTTER", &[on("SHUTTER_OPEN")]);
        advance(&mut d, &mut ctx, 5.2);
        assert_eq!(state(&ctx, DEVICE, "DOME_SHUTTER"), State::Ok);
        write(&mut d, &mut ctx, DEVICE, "ABS_DOME_POSITION", &[("DOME_ABSOLUTE_POSITION", Value::Number(90.0))]);
        advance(&mut d, &mut ctx, 9.2);
        write(&mut d, &mut ctx, DEVICE, "DOME_PARK", &[on("PARK")]);
        assert_eq!(state(&ctx, DEVICE, "DOME_PARK"), State::Busy);
        advance(&mut d, &mut ctx, 9.2);
        assert!(Dome::parked(&ctx) && state(&ctx, DEVICE, "DOME_PARK") == State::Ok);
        write(&mut d, &mut ctx, DEVICE, "ABS_DOME_POSITION", &[("DOME_ABSOLUTE_POSITION", Value::Number(10.0))]);
        assert_eq!(state(&ctx, DEVICE, "ABS_DOME_POSITION"), State::Alert);
    }
}
