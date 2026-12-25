//! Telescope simulator (SDD 5.2). Phase 0 subset: goto, sync, abort, tracking, park, manual motion
//! and timed guide pulses. Periodic error, drift and alt-az reporting come in Phase 1.

use quantum_driver::*;

const DEVICE: &str = "Telescope Simulator";
const EXEC: &str = "indi_simulator_telescope";
const SLEW_DEG_S: f64 = 8.0;
const MOTION_DEG_S: f64 = 0.5;
/// Guide rate: half sidereal, in degrees per second.
const GUIDE_DEG_S: f64 = 0.5 * 15.041 / 3600.0;
/// Right-ascension hours gained per second by a mount that is not tracking.
const DRIFT_H_S: f64 = 1.002_737_9 / 3600.0;

#[derive(Default)]
struct Telescope {
    ra: f64,
    dec: f64,
    target: Option<(f64, f64)>,
    parking: bool,
    /// Seconds left of a guide pulse, signed by direction: (RA, Dec).
    guide: (f64, f64),
}

impl Telescope {
    fn parked(ctx: &Ctx) -> bool {
        ctx.is_on(DEVICE, "TELESCOPE_PARK", "PARK")
    }

    fn publish_position(&self, ctx: &mut Ctx, state: State) {
        ctx.set_numbers(DEVICE, "EQUATORIAL_EOD_COORD", state, &[("RA", self.ra), ("DEC", self.dec)]);
    }

    fn define_connected(&self, ctx: &mut Ctx) {
        use Perm::ReadWrite as RW;
        use Rule::{AtMostOne, OneOfMany};
        ctx.define(Property::number(DEVICE, "EQUATORIAL_EOD_COORD", RW, &[
            ("RA", "%10.6m", 0.0, 24.0, self.ra),
            ("DEC", "%10.6m", -90.0, 90.0, self.dec),
        ]));
        ctx.define(Property::switch(DEVICE, "ON_COORD_SET", RW, OneOfMany, &[("SLEW", false), ("TRACK", true), ("SYNC", false)]));
        ctx.define(Property::switch(DEVICE, "TELESCOPE_ABORT_MOTION", RW, AtMostOne, &[("ABORT", false)]));
        ctx.define(Property::switch(DEVICE, "TELESCOPE_TRACK_STATE", RW, OneOfMany, &[("TRACK_ON", true), ("TRACK_OFF", false)]));
        ctx.define(Property::switch(DEVICE, "TELESCOPE_PARK", RW, OneOfMany, &[("PARK", false), ("UNPARK", true)]));
        ctx.define(Property::switch(DEVICE, "TELESCOPE_MOTION_NS", RW, AtMostOne, &[("MOTION_NORTH", false), ("MOTION_SOUTH", false)]));
        ctx.define(Property::switch(DEVICE, "TELESCOPE_MOTION_WE", RW, AtMostOne, &[("MOTION_WEST", false), ("MOTION_EAST", false)]));
        ctx.define(Property::number(DEVICE, "TELESCOPE_TIMED_GUIDE_NS", RW, &[
            ("TIMED_GUIDE_N", "%g", 0.0, 60000.0, 0.0), ("TIMED_GUIDE_S", "%g", 0.0, 60000.0, 0.0),
        ]));
        ctx.define(Property::number(DEVICE, "TELESCOPE_TIMED_GUIDE_WE", RW, &[
            ("TIMED_GUIDE_W", "%g", 0.0, 60000.0, 0.0), ("TIMED_GUIDE_E", "%g", 0.0, 60000.0, 0.0),
        ]));
        ctx.define(Property::number(DEVICE, "GEOGRAPHIC_COORD", RW, &[
            ("LAT", "%10.6m", -90.0, 90.0, 0.0), ("LONG", "%10.6m", 0.0, 360.0, 0.0), ("ELEV", "%g", -500.0, 10000.0, 0.0),
        ]));
        ctx.define(Property::text(DEVICE, "TIME_UTC", RW, &[("UTC", ""), ("OFFSET", "0")]));
    }
}

const CONNECTED: [&str; 11] = [
    "EQUATORIAL_EOD_COORD", "ON_COORD_SET", "TELESCOPE_ABORT_MOTION", "TELESCOPE_TRACK_STATE", "TELESCOPE_PARK",
    "TELESCOPE_MOTION_NS", "TELESCOPE_MOTION_WE", "TELESCOPE_TIMED_GUIDE_NS", "TELESCOPE_TIMED_GUIDE_WE",
    "GEOGRAPHIC_COORD", "TIME_UTC",
];

impl Driver for Telescope {
    fn name(&self) -> &str {
        EXEC
    }

    fn start(&mut self, ctx: &mut Ctx) {
        ctx.define_device(DEVICE, interface::TELESCOPE, EXEC);
    }

    fn write(&mut self, ctx: &mut Ctx, device: &str, property: &str, values: &Values) {
        if property == "CONNECTION" {
            match ctx.connection(device, values) {
                Some(true) => self.define_connected(ctx),
                Some(false) => CONNECTED.iter().for_each(|p| ctx.delete(DEVICE, p)),
                None => {}
            }
            return;
        }
        let on = |element: &str| values.iter().any(|(n, v)| n == element && *v == Value::Switch(true));
        let number = |element: &str| values.iter().find_map(|(n, v)| match v {
            Value::Number(x) if n == element => Some(*x),
            _ => None,
        });
        match property {
            "EQUATORIAL_EOD_COORD" => {
                let (ra, dec) = (number("RA").unwrap_or(self.ra), number("DEC").unwrap_or(self.dec));
                if Self::parked(ctx) {
                    ctx.message(DEVICE, "[WARNING] Unpark the mount before moving it");
                    self.publish_position(ctx, State::Alert);
                } else if ctx.is_on(DEVICE, "ON_COORD_SET", "SYNC") {
                    (self.ra, self.dec, self.target) = (ra, dec, None);
                    self.publish_position(ctx, State::Ok);
                } else {
                    self.target = Some((ra, dec));
                    self.publish_position(ctx, State::Busy);
                }
            }
            "TELESCOPE_ABORT_MOTION" => {
                self.target = None;
                self.guide = (0.0, 0.0);
                if self.parking {
                    self.parking = false;
                    ctx.set_switches(DEVICE, "TELESCOPE_PARK", State::Idle, &[("PARK", false), ("UNPARK", true)]);
                }
                ctx.set_switches(DEVICE, "TELESCOPE_MOTION_NS", State::Idle, &[("MOTION_NORTH", false), ("MOTION_SOUTH", false)]);
                ctx.set_switches(DEVICE, "TELESCOPE_MOTION_WE", State::Idle, &[("MOTION_WEST", false), ("MOTION_EAST", false)]);
                ctx.set_switches(DEVICE, "TELESCOPE_ABORT_MOTION", State::Ok, &[("ABORT", false)]);
                self.publish_position(ctx, State::Idle);
            }
            "TELESCOPE_PARK" => {
                if on("PARK") && !Self::parked(ctx) {
                    // Park position: the celestial pole, at the current right ascension.
                    self.parking = true;
                    self.target = Some((self.ra, 90.0));
                    ctx.update(DEVICE, property, State::Busy, values);
                    self.publish_position(ctx, State::Busy);
                } else if on("UNPARK") {
                    self.parking = false;
                    self.target = None;
                    ctx.update(DEVICE, property, State::Ok, values);
                    ctx.set_switches(DEVICE, "TELESCOPE_TRACK_STATE", State::Ok, &[("TRACK_ON", false), ("TRACK_OFF", true)]);
                }
            }
            "TELESCOPE_TIMED_GUIDE_NS" => {
                let ms = number("TIMED_GUIDE_N").unwrap_or(0.0) - number("TIMED_GUIDE_S").unwrap_or(0.0);
                self.guide.1 = ms / 1000.0;
                ctx.update(DEVICE, property, State::Busy, values);
            }
            "TELESCOPE_TIMED_GUIDE_WE" => {
                // West increases the hour angle, which lowers right ascension.
                let ms = number("TIMED_GUIDE_E").unwrap_or(0.0) - number("TIMED_GUIDE_W").unwrap_or(0.0);
                self.guide.0 = ms / 1000.0;
                ctx.update(DEVICE, property, State::Busy, values);
            }
            _ => ctx.update(DEVICE, property, State::Ok, values),
        }
    }

    fn tick(&mut self, ctx: &mut Ctx, dt: f64) {
        if !ctx.is_on(DEVICE, "CONNECTION", "CONNECT") {
            return;
        }
        let before = (self.ra, self.dec);
        let mut state = State::Ok;

        if let Some((ra, dec)) = self.target {
            // Shortest way round in right ascension.
            let delta_ra = (ra - self.ra + 36.0) % 24.0 - 12.0;
            let step = SLEW_DEG_S * dt;
            self.ra = (self.ra + delta_ra.clamp(-step / 15.0, step / 15.0)).rem_euclid(24.0);
            self.dec += (dec - self.dec).clamp(-step, step);
            state = State::Busy;
            if (ra - self.ra).abs() < 1e-9 && (dec - self.dec).abs() < 1e-9 {
                (self.ra, self.dec, self.target, state) = (ra, dec, None, State::Ok);
                if std::mem::take(&mut self.parking) {
                    ctx.set_switches(DEVICE, "TELESCOPE_TRACK_STATE", State::Idle, &[("TRACK_ON", false), ("TRACK_OFF", true)]);
                    ctx.set_switches(DEVICE, "TELESCOPE_PARK", State::Ok, &[("PARK", true), ("UNPARK", false)]);
                }
            }
        } else {
            let step = MOTION_DEG_S * dt;
            if ctx.is_on(DEVICE, "TELESCOPE_MOTION_NS", "MOTION_NORTH") {
                self.dec = (self.dec + step).min(90.0);
            }
            if ctx.is_on(DEVICE, "TELESCOPE_MOTION_NS", "MOTION_SOUTH") {
                self.dec = (self.dec - step).max(-90.0);
            }
            if ctx.is_on(DEVICE, "TELESCOPE_MOTION_WE", "MOTION_EAST") {
                self.ra = (self.ra + step / 15.0).rem_euclid(24.0);
            }
            if ctx.is_on(DEVICE, "TELESCOPE_MOTION_WE", "MOTION_WEST") {
                self.ra = (self.ra - step / 15.0).rem_euclid(24.0);
            }
            if ctx.is_on(DEVICE, "TELESCOPE_TRACK_STATE", "TRACK_OFF") && !Self::parked(ctx) {
                self.ra = (self.ra + DRIFT_H_S * dt).rem_euclid(24.0);
            }
        }

        for (left, name, elements, axis) in [
            (&mut self.guide.0, "TELESCOPE_TIMED_GUIDE_WE", ["TIMED_GUIDE_W", "TIMED_GUIDE_E"], &mut self.ra),
            (&mut self.guide.1, "TELESCOPE_TIMED_GUIDE_NS", ["TIMED_GUIDE_N", "TIMED_GUIDE_S"], &mut self.dec),
        ] {
            if *left == 0.0 {
                continue;
            }
            let used = left.abs().min(dt) * left.signum();
            let scale = if name.ends_with("WE") { 15.0 } else { 1.0 };
            *axis += used * GUIDE_DEG_S / scale;
            *left -= used;
            if left.abs() < 1e-6 {
                *left = 0.0;
                ctx.set_numbers(DEVICE, name, State::Idle, &[(elements[0], 0.0), (elements[1], 0.0)]);
            }
        }
        self.dec = self.dec.clamp(-90.0, 90.0);

        let published = ctx.get(DEVICE, "EQUATORIAL_EOD_COORD").map(|p| p.state);
        if before != (self.ra, self.dec) || published == Some(State::Busy) {
            self.publish_position(ctx, state);
        }
    }
}

fn main() -> Result<(), Error> {
    run(Telescope::default())
}
