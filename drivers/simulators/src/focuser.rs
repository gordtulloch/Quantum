//! Focuser simulator.

use crate::approach;
use quantum_driver::*;

const DEVICE: &str = "Focuser Simulator";
const MAX: f64 = 100_000.0;
/// Steps per second at full speed.
const RATE: f64 = 5_000.0;

#[derive(Default)]
pub struct Focuser {
    position: Option<f64>,
    target: Option<f64>,
}

impl Focuser {
    fn position(&self) -> f64 {
        self.position.unwrap_or(MAX / 2.0)
    }

    fn limit(ctx: &Ctx) -> f64 {
        ctx.number(DEVICE, "FOCUS_MAX", "FOCUS_MAX_VALUE")
    }

    fn go(&mut self, ctx: &mut Ctx, target: f64) {
        self.target = Some(target.clamp(0.0, Self::limit(ctx)).round());
        self.publish(ctx, State::Busy);
    }

    fn publish(&self, ctx: &mut Ctx, state: State) {
        ctx.set_numbers(DEVICE, "ABS_FOCUS_POSITION", state, &[("FOCUS_ABSOLUTE_POSITION", self.position())]);
    }

    fn settle(ctx: &mut Ctx, state: State) {
        for (property, element) in [("REL_FOCUS_POSITION", "FOCUS_RELATIVE_POSITION"), ("FOCUS_TIMER", "FOCUS_TIMER_VALUE")] {
            if ctx.get(DEVICE, property).is_some_and(|p| p.state == State::Busy) {
                let value = ctx.number(DEVICE, property, element);
                ctx.set_numbers(DEVICE, property, state, &[(element, value)]);
            }
        }
    }

    fn outward(ctx: &Ctx) -> f64 {
        let outward = ctx.is_on(DEVICE, "FOCUS_MOTION", "FOCUS_OUTWARD");
        let reversed = ctx.is_on(DEVICE, "FOCUS_REVERSE_MOTION", "INDI_ENABLED");
        if outward != reversed { 1.0 } else { -1.0 }
    }
}

impl Device for Focuser {
    fn name(&self) -> &'static str {
        DEVICE
    }

    fn exec(&self) -> &'static str {
        "indi_simulator_focus"
    }

    fn interface(&self) -> u32 {
        interface::FOCUSER
    }

    fn connect(&mut self, ctx: &mut Ctx) {
        use Perm::{ReadOnly as RO, ReadWrite as RW};
        use Rule::{AtMostOne, OneOfMany};
        ctx.define(Property::number(DEVICE, "ABS_FOCUS_POSITION", RW, &[("FOCUS_ABSOLUTE_POSITION", "%.f", 0.0, MAX, self.position())]));
        ctx.define(Property::switch(DEVICE, "FOCUS_MOTION", RW, OneOfMany, &[("FOCUS_INWARD", true), ("FOCUS_OUTWARD", false)]));
        ctx.define(Property::number(DEVICE, "REL_FOCUS_POSITION", RW, &[("FOCUS_RELATIVE_POSITION", "%.f", 0.0, MAX, 0.0)]));
        ctx.define(Property::number(DEVICE, "FOCUS_SPEED", RW, &[("FOCUS_SPEED_VALUE", "%.f", 1.0, 5.0, 5.0)]));
        ctx.define(Property::number(DEVICE, "FOCUS_TIMER", RW, &[("FOCUS_TIMER_VALUE", "%.f", 0.0, 60_000.0, 0.0)]));
        ctx.define(Property::switch(DEVICE, "FOCUS_ABORT_MOTION", RW, AtMostOne, &[("ABORT", false)]));
        ctx.define(Property::number(DEVICE, "FOCUS_MAX", RW, &[("FOCUS_MAX_VALUE", "%.f", 1.0, MAX, MAX)]));
        ctx.define(Property::number(DEVICE, "FOCUS_SYNC", RW, &[("FOCUS_SYNC_VALUE", "%.f", 0.0, MAX, self.position())]));
        ctx.define(Property::switch(DEVICE, "FOCUS_REVERSE_MOTION", RW, OneOfMany, &[("INDI_ENABLED", false), ("INDI_DISABLED", true)]));
        ctx.define(Property::number(DEVICE, "FOCUS_TEMPERATURE", RO, &[("TEMPERATURE", "%.2f", -50.0, 70.0, 10.0)]));
    }

    fn disconnect(&mut self, _ctx: &mut Ctx) {
        self.target = None;
    }

    fn saved(&self) -> &'static [&'static str] {
        &["FOCUS_MAX", "FOCUS_REVERSE_MOTION", "FOCUS_SPEED"]
    }

    fn write(&mut self, ctx: &mut Ctx, property: &str, values: &Values) {
        match property {
            "ABS_FOCUS_POSITION" => {
                if let Some(target) = values.number("FOCUS_ABSOLUTE_POSITION") {
                    self.go(ctx, target);
                }
            }
            "REL_FOCUS_POSITION" => {
                if let Some(steps) = values.number("FOCUS_RELATIVE_POSITION") {
                    ctx.update(DEVICE, property, State::Busy, values);
                    let target = self.position() + steps * Self::outward(ctx);
                    self.go(ctx, target);
                }
            }
            "FOCUS_TIMER" => {
                if let Some(ms) = values.number("FOCUS_TIMER_VALUE") {
                    ctx.update(DEVICE, property, State::Busy, values);
                    let speed = ctx.number(DEVICE, "FOCUS_SPEED", "FOCUS_SPEED_VALUE") / 5.0;
                    let target = self.position() + Self::outward(ctx) * RATE * speed * ms / 1000.0;
                    self.go(ctx, target);
                }
            }
            "FOCUS_SYNC" => {
                if let Some(value) = values.number("FOCUS_SYNC_VALUE") {
                    (self.position, self.target) = (Some(value), None);
                    ctx.update(DEVICE, property, State::Ok, values);
                    self.publish(ctx, State::Ok);
                }
            }
            "FOCUS_ABORT_MOTION" => {
                self.target = None;
                Self::settle(ctx, State::Alert);
                self.publish(ctx, State::Idle);
                ctx.set_switches(DEVICE, property, State::Ok, &[("ABORT", false)]);
            }
            _ => ctx.update(DEVICE, property, State::Ok, values),
        }
    }

    fn tick(&mut self, ctx: &mut Ctx, dt: f64) {
        let Some(target) = self.target else { return };
        let speed = ctx.number(DEVICE, "FOCUS_SPEED", "FOCUS_SPEED_VALUE") / 5.0;
        let (position, arrived) = approach(self.position(), target, RATE * speed * dt);
        self.position = Some(position.round());
        if arrived {
            self.target = None;
            self.publish(ctx, State::Ok);
            Self::settle(ctx, State::Ok);
        } else {
            self.publish(ctx, State::Busy);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::*;

    #[test]
    fn moves_absolutely_relatively_and_aborts() {
        let (mut d, mut ctx) = connect(Focuser::default());
        let position = |ctx: &Ctx| ctx.number(DEVICE, "ABS_FOCUS_POSITION", "FOCUS_ABSOLUTE_POSITION");
        write(&mut d, &mut ctx, DEVICE, "ABS_FOCUS_POSITION", &[("FOCUS_ABSOLUTE_POSITION", Value::Number(52_000.0))]);
        advance(&mut d, &mut ctx, 1.0);
        assert_eq!(position(&ctx), 52_000.0);
        write(&mut d, &mut ctx, DEVICE, "REL_FOCUS_POSITION", &[("FOCUS_RELATIVE_POSITION", Value::Number(500.0))]);
        advance(&mut d, &mut ctx, 1.0);
        assert_eq!(position(&ctx), 51_500.0);
        assert_eq!(state(&ctx, DEVICE, "REL_FOCUS_POSITION"), State::Ok);
        write(&mut d, &mut ctx, DEVICE, "ABS_FOCUS_POSITION", &[("FOCUS_ABSOLUTE_POSITION", Value::Number(0.0))]);
        advance(&mut d, &mut ctx, 1.0);
        write(&mut d, &mut ctx, DEVICE, "FOCUS_ABORT_MOTION", &[("ABORT", Value::Switch(true))]);
        let stopped = position(&ctx);
        advance(&mut d, &mut ctx, 1.0);
        assert!(stopped > 0.0 && position(&ctx) == stopped);
    }
}
