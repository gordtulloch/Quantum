//! GPS simulator: location and time appear after a configurable delay.

use quantum_driver::*;
use quantum_sky::fits::timestamp;
use std::time::SystemTime;

const DEVICE: &str = "GPS Simulator";

#[derive(Default)]
pub struct Gps {
    /// Seconds until a fix.
    waiting: Option<f64>,
}

impl Gps {
    fn search(&mut self, ctx: &mut Ctx) {
        self.waiting = Some(ctx.number(DEVICE, "SIM_DELAY", "SECONDS"));
        let location = ctx.get(DEVICE, "GEOGRAPHIC_COORD").map(Property::values).unwrap_or_default();
        ctx.update(DEVICE, "GEOGRAPHIC_COORD", State::Busy, &location);
        ctx.update(DEVICE, "TIME_UTC", State::Busy, &Values::new());
    }

    fn fix(&mut self, ctx: &mut Ctx) {
        self.waiting = None;
        let location = ["LAT", "LONG", "ELEV"].map(|e| (e, ctx.number(DEVICE, "SIM_LOCATION", e)));
        ctx.set_numbers(DEVICE, "GEOGRAPHIC_COORD", State::Ok, &location);
        // Seconds without fraction, as INDI writes TIME_UTC.
        let utc = timestamp(SystemTime::now()).chars().take(19).collect();
        ctx.update(DEVICE, "TIME_UTC", State::Ok, &vec![("UTC".into(), Value::Text(utc)), ("OFFSET".into(), Value::Text("0".into()))]);
    }
}

impl Device for Gps {
    fn name(&self) -> &'static str {
        DEVICE
    }

    fn exec(&self) -> &'static str {
        "indi_simulator_gps"
    }

    fn interface(&self) -> u32 {
        interface::GPS
    }

    fn connect(&mut self, ctx: &mut Ctx) {
        use Perm::{ReadOnly as RO, ReadWrite as RW};
        let zero = [("LAT", "%10.6m", -90.0, 90.0, 0.0), ("LONG", "%10.6m", 0.0, 360.0, 0.0), ("ELEV", "%g", -500.0, 10000.0, 0.0)];
        ctx.define(Property::number(DEVICE, "GEOGRAPHIC_COORD", RO, &zero));
        ctx.define(Property::text(DEVICE, "TIME_UTC", RO, &[("UTC", ""), ("OFFSET", "0")]));
        ctx.define(Property::switch(DEVICE, "GPS_REFRESH", RW, Rule::AtMostOne, &[("REFRESH", false)]));
        // Where the simulated receiver is: Greenwich until told otherwise.
        ctx.define(Property::number(DEVICE, "SIM_LOCATION", RW, &[
            ("LAT", "%10.6m", -90.0, 90.0, 51.4769), ("LONG", "%10.6m", 0.0, 360.0, 0.0), ("ELEV", "%g", -500.0, 10000.0, 46.0),
        ]));
        ctx.define(Property::number(DEVICE, "SIM_DELAY", RW, &[("SECONDS", "%.f", 0.0, 600.0, 5.0)]));
        self.search(ctx);
    }

    fn disconnect(&mut self, _ctx: &mut Ctx) {
        self.waiting = None;
    }

    fn saved(&self) -> &'static [&'static str] {
        &["SIM_LOCATION", "SIM_DELAY"]
    }

    fn write(&mut self, ctx: &mut Ctx, property: &str, values: &Values) {
        if property == "GPS_REFRESH" {
            ctx.set_switches(DEVICE, property, State::Ok, &[("REFRESH", false)]);
            self.search(ctx);
        } else {
            ctx.update(DEVICE, property, State::Ok, values);
        }
    }

    fn tick(&mut self, ctx: &mut Ctx, dt: f64) {
        let Some(left) = &mut self.waiting else { return };
        *left -= dt;
        if *left <= 0.0 {
            self.fix(ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::*;

    #[test]
    fn fixes_after_the_delay() {
        let (mut d, mut ctx) = connect(Gps::default());
        assert_eq!(state(&ctx, DEVICE, "GEOGRAPHIC_COORD"), State::Busy);
        advance(&mut d, &mut ctx, 5.2);
        assert_eq!(state(&ctx, DEVICE, "GEOGRAPHIC_COORD"), State::Ok);
        assert!(ctx.number(DEVICE, "GEOGRAPHIC_COORD", "LAT") > 51.0);
    }
}
