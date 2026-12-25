//! Rotator simulator.

use crate::turn;
use quantum_driver::*;

const DEVICE: &str = "Rotator Simulator";
/// Degrees per second.
const RATE: f64 = 10.0;

#[derive(Default)]
pub struct Rotator {
    angle: f64,
    target: Option<f64>,
}

impl Rotator {
    fn publish(&self, ctx: &mut Ctx, state: State) {
        ctx.set_numbers(DEVICE, "ABS_ROTATOR_ANGLE", state, &[("ANGLE", self.angle)]);
    }
}

impl Device for Rotator {
    fn name(&self) -> &'static str {
        DEVICE
    }

    fn exec(&self) -> &'static str {
        "indi_simulator_rotator"
    }

    fn interface(&self) -> u32 {
        interface::ROTATOR
    }

    fn connect(&mut self, ctx: &mut Ctx) {
        use Perm::ReadWrite as RW;
        ctx.define(Property::number(DEVICE, "ABS_ROTATOR_ANGLE", RW, &[("ANGLE", "%.2f", 0.0, 360.0, self.angle)]));
        ctx.define(Property::number(DEVICE, "SYNC_ROTATOR_ANGLE", RW, &[("ANGLE", "%.2f", 0.0, 360.0, self.angle)]));
        ctx.define(Property::switch(DEVICE, "ROTATOR_ABORT_MOTION", RW, Rule::AtMostOne, &[("ABORT", false)]));
        ctx.define(Property::switch(DEVICE, "ROTATOR_REVERSE", RW, Rule::OneOfMany,
            &[("INDI_ENABLED", false), ("INDI_DISABLED", true)]));
    }

    fn disconnect(&mut self, _ctx: &mut Ctx) {
        self.target = None;
    }

    fn saved(&self) -> &'static [&'static str] {
        &["ROTATOR_REVERSE"]
    }

    fn write(&mut self, ctx: &mut Ctx, property: &str, values: &Values) {
        match property {
            "ABS_ROTATOR_ANGLE" => {
                if let Some(angle) = values.number("ANGLE") {
                    self.target = Some(angle);
                    self.publish(ctx, State::Busy);
                }
            }
            "SYNC_ROTATOR_ANGLE" => {
                if let Some(angle) = values.number("ANGLE") {
                    (self.angle, self.target) = (angle, None);
                    ctx.update(DEVICE, property, State::Ok, values);
                    self.publish(ctx, State::Ok);
                }
            }
            "ROTATOR_ABORT_MOTION" => {
                self.target = None;
                self.publish(ctx, State::Idle);
                ctx.set_switches(DEVICE, property, State::Ok, &[("ABORT", false)]);
            }
            _ => ctx.update(DEVICE, property, State::Ok, values),
        }
    }

    fn tick(&mut self, ctx: &mut Ctx, dt: f64) {
        let Some(target) = self.target else { return };
        let (angle, arrived) = turn(self.angle, target, RATE * dt);
        self.angle = angle;
        if arrived {
            self.target = None;
        }
        self.publish(ctx, if arrived { State::Ok } else { State::Busy });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::*;

    #[test]
    fn turns_to_an_angle() {
        let (mut d, mut ctx) = connect(Rotator::default());
        write(&mut d, &mut ctx, DEVICE, "ABS_ROTATOR_ANGLE", &[("ANGLE", Value::Number(350.0))]);
        assert_eq!(state(&ctx, DEVICE, "ABS_ROTATOR_ANGLE"), State::Busy);
        advance(&mut d, &mut ctx, 1.1);
        assert_eq!(ctx.number(DEVICE, "ABS_ROTATOR_ANGLE", "ANGLE"), 350.0);
        assert_eq!(state(&ctx, DEVICE, "ABS_ROTATOR_ANGLE"), State::Ok);
    }
}
