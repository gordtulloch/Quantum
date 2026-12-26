use zwo::sdk::{EfwSdk, Wheels};

fn main() -> Result<(), quantum_driver::Error> {
    let simulated = zwo::simulated();
    let sdk: Box<dyn Wheels> =
        if simulated { Box::new(zwo::fake::FakeWheels::default()) } else { Box::new(EfwSdk::load()?) };
    quantum_driver::run_device(zwo::wheel::Efw::new(sdk, zwo::wheel::device_name(simulated)))
}
