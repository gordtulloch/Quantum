//! Telescope simulator (SDD 5.2). It keeps a reported position, which clients see, and a true
//! position that differs by periodic error, drift and guide corrections. The cameras render the
//! true one, published as `SIM_TRUE_COORD`.

use quantum_driver::*;

const DEVICE: &str = "Telescope Simulator";
const EXEC: &str = "indi_simulator_telescope";
const SLEW_DEG_S: f64 = 8.0;
/// Manual motion rates, degrees per second.
const RATES: [(&str, f64); 4] = [("SLEW_GUIDE", 0.004), ("SLEW_CENTERING", 0.1), ("SLEW_FIND", 1.0), ("SLEW_MAX", 8.0)];
/// Guide rate: half sidereal, arc seconds per second.
const GUIDE_ARCSEC_S: f64 = 7.52;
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
    /// Drift and guiding accumulated since the last slew or sync, arc seconds (east, north).
    wander: (f64, f64),
    /// Position in the periodic error cycle, seconds.
    phase: f64,
    /// True position last published.
    published: (f64, f64),
}

impl Telescope {
    fn parked(ctx: &Ctx) -> bool {
        ctx.is_on(DEVICE, "TELESCOPE_PARK", "PARK")
    }

    fn publish_position(&self, ctx: &mut Ctx, state: State) {
        ctx.set_numbers(DEVICE, "EQUATORIAL_EOD_COORD", state, &[("RA", self.ra), ("DEC", self.dec)]);
    }

    /// The true position: reported position plus tracking errors.
    fn true_position(&self, ctx: &Ctx) -> (f64, f64) {
        let setting = |e: &str| ctx.number(DEVICE, "SIM_ERRORS", e);
        let period = setting("PE_PERIOD_S").max(1.0);
        let periodic = setting("PE_ARCSEC") * (std::f64::consts::TAU * self.phase / period).sin();
        let dec = (self.dec + self.wander.1 / 3600.0).clamp(-90.0, 90.0);
        let east = (self.wander.0 + periodic) / 3600.0 / dec.to_radians().cos().max(0.01);
        ((self.ra + east / 15.0).rem_euclid(24.0), dec)
    }

    fn publish_true(&mut self, ctx: &mut Ctx) {
        let now = self.true_position(ctx);
        // A change of under 0.05 arc second is not worth sending.
        if (now.0 - self.published.0).abs() * 54_000.0 > 0.05 || (now.1 - self.published.1).abs() * 3600.0 > 0.05 {
            self.published = now;
            ctx.set_numbers(DEVICE, "SIM_TRUE_COORD", State::Ok, &[("RA", now.0), ("DEC", now.1)]);
        }
    }

    fn forget_errors(&mut self) {
        self.wander = (0.0, 0.0);
        self.phase = 0.0;
    }
}

impl Device for Telescope {
    fn name(&self) -> &'static str {
        DEVICE
    }

    fn exec(&self) -> &'static str {
        EXEC
    }

    fn interface(&self) -> u32 {
        interface::TELESCOPE | interface::GUIDER
    }

    fn saved(&self) -> &'static [&'static str] {
        &["GEOGRAPHIC_COORD", "SIM_ERRORS", "TELESCOPE_PARK_POSITION", "TELESCOPE_SLEW_RATE"]
    }

    fn disconnect(&mut self, _ctx: &mut Ctx) {
        self.target = None;
        self.parking = false;
        self.guide = (0.0, 0.0);
    }

    fn connect(&mut self, ctx: &mut Ctx) {
        use Perm::{ReadOnly as RO, ReadWrite as RW};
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
        let rates: Vec<(&str, bool)> = RATES.iter().map(|&(n, _)| (n, n == "SLEW_FIND")).collect();
        ctx.define(Property::switch(DEVICE, "TELESCOPE_SLEW_RATE", RW, OneOfMany, &rates));
        // A negative park RA means "park at whatever RA the mount has".
        ctx.define(Property::number(DEVICE, "TELESCOPE_PARK_POSITION", RW, &[
            ("PARK_RA", "%10.6m", -1.0, 24.0, -1.0), ("PARK_DEC", "%10.6m", -90.0, 90.0, 90.0),
        ]));
        ctx.define(Property::switch(DEVICE, "TELESCOPE_PARK_OPTION", RW, AtMostOne,
            &[("PARK_CURRENT", false), ("PARK_DEFAULT", false)]));
        ctx.define(Property::number(DEVICE, "SIM_ERRORS", RW, &[
            ("PE_ARCSEC", "%g", 0.0, 120.0, 5.0), ("PE_PERIOD_S", "%g", 1.0, 3600.0, 480.0),
            ("DRIFT_RA", "%g", -10.0, 10.0, 0.02), ("DRIFT_DEC", "%g", -10.0, 10.0, 0.02),
        ]));
        ctx.define(Property::number(DEVICE, "SIM_TRUE_COORD", RO, &[
            ("RA", "%10.6m", 0.0, 24.0, self.ra), ("DEC", "%10.6m", -90.0, 90.0, self.dec),
        ]));
        self.published = (self.ra, self.dec);
    }

    fn write(&mut self, ctx: &mut Ctx, property: &str, values: &Values) {
        let on = |element: &str| values.on(element);
        let number = |element: &str| values.number(element);
        match property {
            "EQUATORIAL_EOD_COORD" => {
                let (ra, dec) = (number("RA").unwrap_or(self.ra), number("DEC").unwrap_or(self.dec));
                if Self::parked(ctx) {
                    ctx.message(DEVICE, "[WARNING] Unpark the mount before moving it");
                    self.publish_position(ctx, State::Alert);
                } else if ctx.is_on(DEVICE, "ON_COORD_SET", "SYNC") {
                    (self.ra, self.dec, self.target) = (ra, dec, None);
                    self.forget_errors();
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
                    let park_ra = ctx.number(DEVICE, "TELESCOPE_PARK_POSITION", "PARK_RA");
                    let park_dec = ctx.number(DEVICE, "TELESCOPE_PARK_POSITION", "PARK_DEC");
                    self.parking = true;
                    self.target = Some((if park_ra < 0.0 { self.ra } else { park_ra }, park_dec));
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
            "TELESCOPE_PARK_OPTION" => {
                let (ra, dec) = if on("PARK_CURRENT") { (self.ra, self.dec) } else { (-1.0, 90.0) };
                ctx.set_numbers(DEVICE, "TELESCOPE_PARK_POSITION", State::Ok, &[("PARK_RA", ra), ("PARK_DEC", dec)]);
                ctx.set_switches(DEVICE, property, State::Ok, &[("PARK_CURRENT", false), ("PARK_DEFAULT", false)]);
            }
            _ => ctx.update(DEVICE, property, State::Ok, values),
        }
    }

    fn tick(&mut self, ctx: &mut Ctx, dt: f64) {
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
                self.forget_errors();
                if std::mem::take(&mut self.parking) {
                    ctx.set_switches(DEVICE, "TELESCOPE_TRACK_STATE", State::Idle, &[("TRACK_ON", false), ("TRACK_OFF", true)]);
                    ctx.set_switches(DEVICE, "TELESCOPE_PARK", State::Ok, &[("PARK", true), ("UNPARK", false)]);
                }
            }
        } else {
            let rate = RATES.iter().find(|(n, _)| ctx.is_on(DEVICE, "TELESCOPE_SLEW_RATE", n)).map_or(1.0, |(_, r)| *r);
            let step = rate * dt;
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
            } else if !Self::parked(ctx) {
                self.phase += dt;
                self.wander.0 += ctx.number(DEVICE, "SIM_ERRORS", "DRIFT_RA") * dt;
                self.wander.1 += ctx.number(DEVICE, "SIM_ERRORS", "DRIFT_DEC") * dt;
            }
        }

        // Guide pulses move the true position only, as corrections to tracking errors do.
        for (left, name, elements, axis) in [
            (&mut self.guide.0, "TELESCOPE_TIMED_GUIDE_WE", ["TIMED_GUIDE_W", "TIMED_GUIDE_E"], &mut self.wander.0),
            (&mut self.guide.1, "TELESCOPE_TIMED_GUIDE_NS", ["TIMED_GUIDE_N", "TIMED_GUIDE_S"], &mut self.wander.1),
        ] {
            if *left == 0.0 {
                continue;
            }
            let used = left.abs().min(dt) * left.signum();
            *axis += used * GUIDE_ARCSEC_S;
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
        self.publish_true(ctx);
    }
}

fn main() -> Result<(), Error> {
    run_device(Telescope::default())
}
