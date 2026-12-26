//! List the ZWO hardware the libraries can see, and print the layouts the drivers assume.
//! Nothing is opened or moved.

use zwo::sdk::*;

fn main() {
    use std::mem::{offset_of, size_of};
    println!("ASI_CAMERA_INFO {}", size_of::<CameraInfo>());
    println!("ASI_CAMERA_INFO.CameraID {}", offset_of!(CameraInfo, id));
    println!("ASI_CAMERA_INFO.SupportedBins {}", offset_of!(CameraInfo, supported_bins));
    println!("ASI_CAMERA_INFO.PixelSize {}", offset_of!(CameraInfo, pixel_size));
    println!("ASI_CAMERA_INFO.ElecPerADU {}", offset_of!(CameraInfo, electrons_per_adu));
    println!("ASI_CAMERA_INFO.BitDepth {}", offset_of!(CameraInfo, bit_depth));
    println!("ASI_CONTROL_CAPS {}", size_of::<ControlCaps>());
    println!("ASI_CONTROL_CAPS.MaxValue {}", offset_of!(ControlCaps, max));
    println!("ASI_CONTROL_CAPS.ControlType {}", offset_of!(ControlCaps, control));
    println!("EFW_INFO {}", size_of::<WheelInfo>());
    println!("EFW_INFO.slotNum {}", offset_of!(WheelInfo, slots));
    match AsiSdk::load() {
        Ok(mut sdk) => {
            let cameras = sdk.list();
            println!("camera library {}: {} camera(s)", sdk.version(), cameras.len());
            for c in cameras {
                println!("  {} {}x{} {} um", text(&c.name), c.max_width, c.max_height, c.pixel_size);
            }
        }
        Err(e) => println!("{e}"),
    }
    match EfwSdk::load() {
        Ok(mut sdk) => println!("filter wheel library {}: {} wheel(s)", sdk.version(), sdk.list().len()),
        Err(e) => println!("{e}"),
    }
}
