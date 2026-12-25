//! Filter wheel simulator.

use quantum_driver::*;

const DEVICE: &str = "Filter Simulator";
const NAMES: [&str; 8] = ["Red", "Green", "Blue", "H_Alpha", "SII", "OIII", "LPR", "Luminance"];
/// Seconds to move one slot.
const SLOT_SECONDS: f64 = 1.0;

#[derive(Default)]
pub struct Wheel {
    /// Target slot and seconds left.
    moving: Option<(f64, f64)>,
}

impl Device for Wheel {
    fn name(&self) -> &'static str {
        DEVICE
    }

    fn exec(&self) -> &'static str {
        "indi_simulator_wheel"
    }

    fn interface(&self) -> u32 {
        interface::FILTER
    }

    fn connect(&mut self, ctx: &mut Ctx) {
        ctx.define(Property::number(DEVICE, "FILTER_SLOT", Perm::ReadWrite, &[("FILTER_SLOT_VALUE", "%.f", 1.0, 8.0, 1.0)]));
        let elements: Vec<(String, &str)> =
            NAMES.iter().enumerate().map(|(i, n)| (format!("FILTER_SLOT_NAME_{}", i + 1), *n)).collect();
        let elements: Vec<(&str, &str)> = elements.iter().map(|(n, v)| (n.as_str(), *v)).collect();
        ctx.define(Property::text(DEVICE, "FILTER_NAME", Perm::ReadWrite, &elements));
    }

    fn disconnect(&mut self, _ctx: &mut Ctx) {
        self.moving = None;
    }

    fn saved(&self) -> &'static [&'static str] {
        &["FILTER_NAME"]
    }

    fn write(&mut self, ctx: &mut Ctx, property: &str, values: &Values) {
        match property {
            "FILTER_SLOT" => {
                let Some(target) = values.number("FILTER_SLOT_VALUE").map(f64::round) else { return };
                let now = ctx.number(DEVICE, property, "FILTER_SLOT_VALUE");
                // The wheel turns whichever way is shorter.
                let distance = (target - now).abs().min(8.0 - (target - now).abs());
                self.moving = Some((target, distance * SLOT_SECONDS));
                ctx.set_numbers(DEVICE, property, State::Busy, &[("FILTER_SLOT_VALUE", now)]);
            }
            _ => ctx.update(DEVICE, property, State::Ok, values),
        }
    }

    fn tick(&mut self, ctx: &mut Ctx, dt: f64) {
        let Some((target, left)) = &mut self.moving else { return };
        *left -= dt;
        if *left <= 0.0 {
            let target = *target;
            self.moving = None;
            ctx.set_numbers(DEVICE, "FILTER_SLOT", State::Ok, &[("FILTER_SLOT_VALUE", target)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::*;

    #[test]
    fn moving_takes_time_the_short_way() {
        let (mut d, mut ctx) = connect(Wheel::default());
        write(&mut d, &mut ctx, DEVICE, "FILTER_SLOT", &[("FILTER_SLOT_VALUE", Value::Number(8.0))]);
        assert_eq!(state(&ctx, DEVICE, "FILTER_SLOT"), State::Busy);
        advance(&mut d, &mut ctx, 1.1);
        assert_eq!(state(&ctx, DEVICE, "FILTER_SLOT"), State::Ok);
        assert_eq!(ctx.number(DEVICE, "FILTER_SLOT", "FILTER_SLOT_VALUE"), 8.0);
    }
}
