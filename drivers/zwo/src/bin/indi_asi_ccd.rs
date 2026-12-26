use zwo::sdk::{AsiSdk, Cameras};

fn main() -> Result<(), quantum_driver::Error> {
    let simulated = zwo::simulated();
    let mut sdk: Box<dyn Cameras> =
        if simulated { Box::new(zwo::fake::FakeCameras::default()) } else { Box::new(AsiSdk::load()?) };
    let name = zwo::camera::device_name(sdk.as_mut(), simulated);
    quantum_driver::run_device(zwo::camera::AsiCamera::new(sdk, name))
}
