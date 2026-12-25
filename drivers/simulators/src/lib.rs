//! The simulators other than telescope and camera (SDD 5.5).

pub mod dome;
pub mod focuser;
pub mod gps;
pub mod panel;
pub mod rotator;
pub mod weather;
pub mod wheel;

/// Step from `now` towards `target` by at most `step`; returns the new value and whether it arrived.
fn approach(now: f64, target: f64, step: f64) -> (f64, bool) {
    if (target - now).abs() <= step {
        (target, true)
    } else {
        (now + step.copysign(target - now), false)
    }
}

/// The same for an angle in degrees, going the shorter way round.
fn turn(now: f64, target: f64, step: f64) -> (f64, bool) {
    let delta = (target - now + 540.0).rem_euclid(360.0) - 180.0;
    let (moved, arrived) = approach(0.0, delta, step);
    if arrived {
        (target.rem_euclid(360.0), true)
    } else {
        ((now + moved).rem_euclid(360.0), false)
    }
}

#[cfg(test)]
pub(crate) mod harness {
    use quantum_driver::*;

    /// A connected driver with no server (SDK-060).
    pub fn connect<D: Device>(device: D) -> (Simple<D>, Ctx) {
        let name = device.name();
        let mut driver = Simple::new(device);
        let mut ctx = Ctx::default();
        driver.start(&mut ctx);
        write(&mut driver, &mut ctx, name, "CONNECTION", &[("CONNECT", Value::Switch(true))]);
        (driver, ctx)
    }

    pub fn write<D: Device>(driver: &mut Simple<D>, ctx: &mut Ctx, device: &str, property: &str, values: &[(&str, Value)]) {
        let values: Values = values.iter().map(|(n, v)| (n.to_string(), v.clone())).collect();
        if let Some(p) = ctx.get(device, property) {
            p.validate(&values).expect("a request the server would accept");
        }
        driver.write(ctx, device, property, &values);
    }

    pub fn advance<D: Device>(driver: &mut Simple<D>, ctx: &mut Ctx, seconds: f64) {
        for _ in 0..(seconds * 10.0).ceil() as usize {
            driver.tick(ctx, 0.1);
        }
    }

    pub fn state(ctx: &Ctx, device: &str, property: &str) -> State {
        ctx.get(device, property).expect("defined").state
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles_take_the_short_way() {
        assert_eq!(turn(350.0, 10.0, 5.0), (355.0, false));
        assert_eq!(turn(10.0, 350.0, 30.0), (350.0, true));
    }
}
