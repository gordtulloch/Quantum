fn main() -> Result<(), quantum_driver::Error> {
    quantum_driver::run_device(simulators::focuser::Focuser::default())
}
