//! A stand-in for ZWO's SDKs: an ASI183MM Pro and a seven-slot EFW, for tests and for trying
//! the drivers without hardware.

use crate::sdk::*;
use std::ffi::{c_char, c_int, c_long};
use std::time::Instant;

fn chars<const N: usize>(text: &str) -> [c_char; N] {
    let mut out = [0; N];
    for (to, from) in out.iter_mut().zip(text.bytes().take(N - 1)) {
        *to = from as c_char;
    }
    out
}

pub struct FakeCameras {
    open: bool,
    values: [c_long; 32],
    roi: (c_int, c_int, c_int),
    started: Option<Instant>,
    dark: bool,
    /// Set to make every call fail as though the cable had been pulled.
    pub removed: bool,
}

impl Default for FakeCameras {
    fn default() -> Self {
        let mut values = [0; 32];
        values[GAIN as usize] = 111;
        values[OFFSET as usize] = 10;
        values[TEMPERATURE as usize] = 200;
        values[EXPOSURE as usize] = 100_000;
        FakeCameras { open: false, values, roi: (5496, 3672, 1), started: None, dark: false, removed: false }
    }
}

impl FakeCameras {
    fn ready(&self) -> Result<()> {
        if self.removed {
            Err(ERROR_CAMERA_REMOVED)
        } else if self.open {
            Ok(())
        } else {
            Err(4)
        }
    }
}

impl Cameras for FakeCameras {
    fn version(&self) -> String {
        "simulated".into()
    }

    fn list(&mut self) -> Vec<CameraInfo> {
        if self.removed {
            return Vec::new();
        }
        let mut supported_bins = [0; 16];
        supported_bins[..4].copy_from_slice(&[1, 2, 3, 4]);
        vec![CameraInfo {
            name: chars("ZWO ASI183MM Pro"),
            id: 0,
            max_height: 3672,
            max_width: 5496,
            is_colour: 0,
            bayer_pattern: 0,
            supported_bins,
            supported_formats: [0, IMG_RAW16, -1, 0, 0, 0, 0, 0],
            pixel_size: 2.4,
            mechanical_shutter: 0,
            st4_port: 0,
            is_cooled: 1,
            is_usb3_host: 1,
            is_usb3_camera: 1,
            electrons_per_adu: 3.6,
            bit_depth: 12,
            is_trigger_camera: 0,
            unused: [0; 16],
        }]
    }

    fn open(&mut self, _id: c_int) -> Result<()> {
        if self.removed {
            return Err(ERROR_CAMERA_REMOVED);
        }
        self.open = true;
        Ok(())
    }

    fn close(&mut self, _id: c_int) {
        self.open = false;
        self.started = None;
    }

    fn controls(&mut self, _id: c_int) -> Result<Vec<ControlCaps>> {
        self.ready()?;
        let control = |name: &str, control: c_int, min: c_long, max: c_long, writable: c_int| ControlCaps {
            name: chars(name),
            description: chars(name),
            max,
            min,
            default: self.values[control as usize],
            is_auto_supported: 0,
            is_writable: writable,
            control,
            unused: [0; 32],
        };
        Ok(vec![
            control("Gain", GAIN, 0, 450, 1),
            control("Exposure", EXPOSURE, 32, 2_000_000_000, 1),
            control("Offset", OFFSET, 0, 80, 1),
            control("Temperature", TEMPERATURE, -500, 1000, 0),
            control("CoolPowerPerc", COOLER_POWER, 0, 100, 0),
            control("TargetTemp", TARGET_TEMP, -40, 30, 1),
            control("CoolerOn", COOLER_ON, 0, 1, 1),
        ])
    }

    fn get(&mut self, _id: c_int, control: c_int) -> Result<c_long> {
        self.ready()?;
        if control == TEMPERATURE {
            // Move a degree towards the target each time it is read.
            let target = if self.values[COOLER_ON as usize] == 1 { self.values[TARGET_TEMP as usize] * 10 } else { 200 };
            let now = self.values[TEMPERATURE as usize];
            self.values[TEMPERATURE as usize] = now + (target - now).clamp(-10, 10);
            self.values[COOLER_POWER as usize] = if self.values[COOLER_ON as usize] == 1 { ((200 - now) / 6).clamp(0, 100) } else { 0 };
        }
        Ok(self.values[control as usize])
    }

    fn set(&mut self, _id: c_int, control: c_int, value: c_long) -> Result<()> {
        self.ready()?;
        self.values[control as usize] = value;
        Ok(())
    }

    fn set_roi(&mut self, _id: c_int, x: c_int, y: c_int, width: c_int, height: c_int, bin: c_int) -> Result<()> {
        self.ready()?;
        // The real SDK's rules.
        if width % 8 != 0 || height % 2 != 0 || width <= 0 || height <= 0 || x < 0 || y < 0
            || (x + width) * bin > 5496 || (y + height) * bin > 3672
        {
            return Err(8);
        }
        self.roi = (width, height, bin);
        Ok(())
    }

    fn start_exposure(&mut self, _id: c_int, dark: bool) -> Result<()> {
        self.ready()?;
        self.dark = dark;
        self.started = Some(Instant::now());
        Ok(())
    }

    fn stop_exposure(&mut self, _id: c_int) {
        self.started = None;
    }

    fn exposure_status(&mut self, _id: c_int) -> Result<c_int> {
        self.ready()?;
        let Some(started) = self.started else { return Ok(0) };
        let done = started.elapsed().as_secs_f64() * 1e6 >= self.values[EXPOSURE as usize] as f64;
        Ok(if done { EXPOSURE_SUCCESS } else { EXPOSURE_WORKING })
    }

    fn data(&mut self, _id: c_int, pixels: &mut [u16]) -> Result<()> {
        self.ready()?;
        let (width, height, _) = self.roi;
        if pixels.len() != (width * height) as usize {
            return Err(13);
        }
        // A level with a gradient, so that orientation and size can be seen. 12 bits in 16.
        let level = self.values[OFFSET as usize] * 16 + if self.dark { 0 } else { self.values[GAIN as usize] * 16 };
        for (i, p) in pixels.iter_mut().enumerate() {
            *p = (level as usize + (i % width as usize) / 8 * 16).min(65520) as u16;
        }
        self.started = None;
        Ok(())
    }
}

#[derive(Default)]
pub struct FakeWheels {
    open: bool,
    position: c_int,
    /// Position reads still to report "turning".
    turning: u32,
}

impl Wheels for FakeWheels {
    fn version(&self) -> String {
        "simulated".into()
    }

    fn list(&mut self) -> Vec<c_int> {
        vec![0]
    }

    fn open(&mut self, _id: c_int) -> Result<()> {
        self.open = true;
        Ok(())
    }

    fn close(&mut self, _id: c_int) {
        self.open = false;
    }

    fn info(&mut self, _id: c_int) -> Result<WheelInfo> {
        Ok(WheelInfo { id: 0, name: chars("EFW"), slots: 7 })
    }

    fn position(&mut self, _id: c_int) -> Result<c_int> {
        if self.turning > 0 {
            self.turning -= 1;
            return Ok(-1);
        }
        Ok(self.position)
    }

    fn set_position(&mut self, _id: c_int, position: c_int) -> Result<()> {
        if !(0..7).contains(&position) {
            return Err(3);
        }
        self.position = position;
        self.turning = 10;
        Ok(())
    }

    fn calibrate(&mut self, _id: c_int) -> Result<()> {
        self.position = 0;
        self.turning = 30;
        Ok(())
    }

    fn set_unidirectional(&mut self, _id: c_int, _on: bool) -> Result<()> {
        Ok(())
    }
}
