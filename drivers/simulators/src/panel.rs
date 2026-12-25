//! Flat-field light panel simulator.

use quantum_driver::*;

const DEVICE: &str = "Light Panel Simulator";

#[derive(Default)]
pub struct Panel;

impl Device for Panel {
    fn name(&self) -> &'static str {
        DEVICE
    }

    fn exec(&self) -> &'static str {
        "indi_simulator_lightpanel"
    }

    fn interface(&self) -> u32 {
        interface::LIGHTBOX | interface::AUX
    }

    fn connect(&mut self, ctx: &mut Ctx) {
        use Perm::ReadWrite as RW;
        ctx.define(Property::switch(DEVICE, "FLAT_LIGHT_CONTROL", RW, Rule::OneOfMany,
            &[("FLAT_LIGHT_ON", false), ("FLAT_LIGHT_OFF", true)]));
        ctx.define(Property::number(DEVICE, "FLAT_LIGHT_INTENSITY", RW, &[("FLAT_LIGHT_INTENSITY_VALUE", "%.f", 0.0, 255.0, 128.0)]));
    }

    fn saved(&self) -> &'static [&'static str] {
        &["FLAT_LIGHT_INTENSITY"]
    }

    fn write(&mut self, ctx: &mut Ctx, property: &str, values: &Values) {
        ctx.update(DEVICE, property, State::Ok, values);
    }
}
