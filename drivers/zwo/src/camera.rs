//! ZWO ASI camera: single exposures, subframes, binning, gain and offset, and cooling.

use crate::sdk::{self, CameraInfo, Cameras, ControlCaps};
use quantum_driver::*;
use quantum_sky::fits::{Card, timestamp, write_u16};
use std::ffi::{c_int, c_long};
use std::time::SystemTime;

const TELESCOPE: &str = "Telescope Simulator";
/// Controls with their own properties, left out of `CCD_CONTROLS`.
const OWN: [c_int; 5] = [sdk::EXPOSURE, sdk::TEMPERATURE, sdk::COOLER_POWER, sdk::TARGET_TEMP, sdk::COOLER_ON];

struct Pending {
    seconds: f64,
    started: SystemTime,
    /// Seconds to go, for reporting; the camera says when it has finished.
    left: f64,
    width: usize,
    height: usize,
    binning: usize,
    x: usize,
    y: usize,
    dark: bool,
}

pub struct AsiCamera {
    sdk: Box<dyn Cameras>,
    name: &'static str,
    /// The camera, while connected.
    info: Option<CameraInfo>,
    controls: Vec<ControlCaps>,
    pending: Option<Pending>,
    since_temperature: f64,
    target: Option<f64>,
    mount: String,
    /// Where the telescope says it points: RA hours, Dec degrees.
    pointing: Option<(f64, f64)>,
}

/// The INDI device name for the first camera connected. Read once, when the driver starts.
pub fn device_name(sdk: &mut dyn Cameras, simulated: bool) -> &'static str {
    let model = sdk.list().first().map(|c| sdk::text(&c.name).trim_start_matches("ZWO ").to_string());
    let mut name = match model {
        Some(model) => format!("ZWO CCD {model}"),
        None => "ZWO CCD".to_string(),
    };
    if simulated {
        name.push_str(" (simulated)");
    }
    // One name for the life of the process.
    name.leak()
}

impl AsiCamera {
    pub fn new(sdk: Box<dyn Cameras>, name: &'static str) -> Self {
        AsiCamera {
            sdk, name, info: None, controls: Vec::new(), pending: None,
            since_temperature: 0.0, target: None, mount: TELESCOPE.into(), pointing: None,
        }
    }

    fn control(&self, control: c_int) -> Option<&ControlCaps> {
        self.controls.iter().find(|c| c.control == control)
    }

    fn id(&self) -> Option<c_int> {
        self.info.map(|i| i.id)
    }

    /// Report an SDK failure; a removed camera is disconnected.
    fn failed(&mut self, ctx: &mut Ctx, what: &str, code: c_int) {
        ctx.message(self.name, format!("[ERROR] {what} failed (ZWO error {code})"));
        if code == sdk::ERROR_CAMERA_REMOVED {
            ctx.message(self.name, "[ERROR] The camera has been removed; reconnect it and press Connect");
            self.disconnect(ctx);
            ctx.set_switches(self.name, "CONNECTION", State::Alert, &[("CONNECT", false), ("DISCONNECT", true)]);
            for p in ctx.names(self.name) {
                if !["CONNECTION", "DRIVER_INFO", "CONFIG_PROCESS"].contains(&p.as_str()) {
                    ctx.delete(self.name, &p);
                }
            }
        }
    }

    fn expose(&mut self, ctx: &mut Ctx, seconds: f64) -> std::result::Result<Pending, (&'static str, c_int)> {
        let d = self.name;
        let info = self.info.ok_or(("Exposure", 4))?;
        let number = |p: &str, e: &str| ctx.number(d, p, e);
        let binning = number("CCD_BINNING", "HOR_BIN").max(1.0) as usize;
        // The SDK takes binned sizes: width a multiple of 8, height of 2.
        let (full_w, full_h) = (info.max_width as usize / binning, info.max_height as usize / binning);
        let width = (number("CCD_FRAME", "WIDTH") as usize / binning).clamp(8, full_w) & !7;
        let height = (number("CCD_FRAME", "HEIGHT") as usize / binning).clamp(2, full_h) & !1;
        let x = (number("CCD_FRAME", "X") as usize / binning).min(full_w - width) & !1;
        let y = (number("CCD_FRAME", "Y") as usize / binning).min(full_h - height) & !1;
        self.sdk
            .set_roi(info.id, x as c_int, y as c_int, width as c_int, height as c_int, binning as c_int)
            .map_err(|e| ("Setting the frame", e))?;
        let limit = |c: &ControlCaps| (seconds * 1e6).round().clamp(c.min as f64, c.max as f64) as c_long;
        let micros = self.control(sdk::EXPOSURE).map_or((seconds * 1e6).round() as c_long, limit);
        self.sdk.set(info.id, sdk::EXPOSURE, micros).map_err(|e| ("Setting the exposure", e))?;
        let dark = ctx.is_on(d, "CCD_FRAME_TYPE", "FRAME_DARK") || ctx.is_on(d, "CCD_FRAME_TYPE", "FRAME_BIAS");
        self.sdk.start_exposure(info.id, dark).map_err(|e| ("Starting the exposure", e))?;
        Ok(Pending { seconds, started: SystemTime::now(), left: seconds, width, height, binning, x, y, dark })
    }

    fn deliver(&mut self, ctx: &mut Ctx, p: &Pending) -> std::result::Result<(), c_int> {
        let d = self.name;
        let info = self.info.ok_or(4)?;
        let mut pixels = vec![0u16; p.width * p.height];
        self.sdk.data(info.id, &mut pixels)?;
        let kind = ["Light", "Bias", "Dark", "Flat"]
            .into_iter()
            .find(|k| ctx.is_on(d, "CCD_FRAME_TYPE", &format!("FRAME_{}", k.to_uppercase())))
            .unwrap_or(if p.dark { "Dark" } else { "Light" });
        let pixel = info.pixel_size * p.binning as f64;
        let image_type = format!("{kind} Frame");
        let date = timestamp(p.started);
        let mut cards = vec![
            Card::Number("EXPTIME", p.seconds),
            Card::Text("FRAME", kind),
            Card::Text("IMAGETYP", &image_type),
            Card::Integer("XBINNING", p.binning as i64),
            Card::Integer("YBINNING", p.binning as i64),
            Card::Number("XPIXSZ", pixel),
            Card::Number("YPIXSZ", pixel),
            Card::Text("INSTRUME", d),
            Card::Text("DATE-OBS", &date),
            Card::Text("SWCREATE", "Quantum"),
        ];
        for (key, control) in [("GAIN", sdk::GAIN), ("OFFSET", sdk::OFFSET)] {
            if let Ok(value) = self.sdk.get(info.id, control) {
                cards.push(Card::Integer(key, i64::from(value)));
            }
        }
        if info.is_cooled != 0 {
            cards.push(Card::Number("CCD-TEMP", ctx.number(d, "CCD_TEMPERATURE", "CCD_TEMPERATURE_VALUE")));
        }
        let focal = ctx.number(d, "SCOPE_INFO", "FOCAL_LENGTH");
        if focal > 0.0 {
            cards.push(Card::Number("FOCALLEN", focal));
            cards.push(Card::Number("APTDIA", ctx.number(d, "SCOPE_INFO", "APERTURE")));
        }
        if let Some((ra, dec)) = self.pointing {
            cards.push(Card::Number("RA", ra * 15.0));
            cards.push(Card::Number("DEC", dec));
        }
        const PATTERNS: [&str; 4] = ["RGGB", "BGGR", "GRBG", "GBRG"];
        if info.is_colour != 0 && p.binning == 1 {
            cards.push(Card::Text("BAYERPAT", PATTERNS[(info.bayer_pattern as usize).min(3)]));
            cards.push(Card::Integer("XBAYROFF", (p.x % 2) as i64));
            cards.push(Card::Integer("YBAYROFF", (p.y % 2) as i64));
        }
        let fits = write_u16(p.width, p.height, &pixels, &cards);
        ctx.blob(d, "CCD1", "CCD1", ".fits", fits);
        Ok(())
    }

    fn read_temperature(&mut self, ctx: &mut Ctx) {
        let (d, Some(id)) = (self.name, self.id()) else { return };
        let temperature = match self.sdk.get(id, sdk::TEMPERATURE) {
            // The SDK reports tenths of a degree.
            Ok(tenths) => tenths as f64 / 10.0,
            Err(e) => return self.failed(ctx, "Reading the temperature", e),
        };
        if ctx.get(d, "CCD_TEMPERATURE").is_none() {
            return;
        }
        let arrived = self.target.is_none_or(|t| (t - temperature).abs() <= 0.5);
        if arrived {
            self.target = None;
        }
        let state = if arrived { State::Ok } else { State::Busy };
        ctx.set_numbers(d, "CCD_TEMPERATURE", state, &[("CCD_TEMPERATURE_VALUE", temperature)]);
        if self.control(sdk::COOLER_POWER).is_some()
            && let Ok(power) = self.sdk.get(id, sdk::COOLER_POWER)
        {
            ctx.set_numbers(d, "CCD_COOLER_POWER", State::Ok, &[("CCD_COOLER_VALUE", power as f64)]);
        }
    }
}

impl Device for AsiCamera {
    fn name(&self) -> &'static str {
        self.name
    }

    fn exec(&self) -> &'static str {
        "indi_asi_ccd"
    }

    fn interface(&self) -> u32 {
        interface::CCD
    }

    fn open(&mut self) -> std::result::Result<(), String> {
        let info = self.sdk.list().first().copied().ok_or("no ZWO camera found; check the cable and ZWO's camera driver")?;
        self.sdk.open(info.id).map_err(|e| format!("cannot open the camera (ZWO error {e}); is another program using it?"))?;
        match self.sdk.controls(info.id) {
            Ok(controls) => (self.info, self.controls) = (Some(info), controls),
            Err(e) => {
                self.sdk.close(info.id);
                return Err(format!("cannot read the camera's controls (ZWO error {e})"));
            }
        }
        Ok(())
    }

    fn connect(&mut self, ctx: &mut Ctx) {
        use Perm::{ReadOnly as RO, ReadWrite as RW};
        use Rule::{AtMostOne, OneOfMany};
        let Some(info) = self.info else { return };
        let d = self.name;
        let (w, h, pixel) = (info.max_width as f64, info.max_height as f64, info.pixel_size);
        ctx.define(Property::number(d, "CCD_INFO", RO, &[
            ("CCD_MAX_X", "%.f", 0.0, w, w), ("CCD_MAX_Y", "%.f", 0.0, h, h),
            ("CCD_PIXEL_SIZE", "%.2f", 0.0, 40.0, pixel),
            ("CCD_PIXEL_SIZE_X", "%.2f", 0.0, 40.0, pixel), ("CCD_PIXEL_SIZE_Y", "%.2f", 0.0, 40.0, pixel),
            ("CCD_BITSPERPIXEL", "%.f", 8.0, 64.0, 16.0),
        ]));
        ctx.define(Property::number(d, "CCD_FRAME", RW, &[
            ("X", "%.f", 0.0, w - 1.0, 0.0), ("Y", "%.f", 0.0, h - 1.0, 0.0),
            ("WIDTH", "%.f", 1.0, w, w), ("HEIGHT", "%.f", 1.0, h, h),
        ]));
        let max_bin = f64::from(info.supported_bins.iter().take_while(|b| **b > 0).copied().max().unwrap_or(1));
        ctx.define(Property::number(d, "CCD_BINNING", RW, &[("HOR_BIN", "%.f", 1.0, max_bin, 1.0), ("VER_BIN", "%.f", 1.0, max_bin, 1.0)]));
        ctx.define(Property::switch(d, "CCD_FRAME_TYPE", RW, OneOfMany,
            &[("FRAME_LIGHT", true), ("FRAME_BIAS", false), ("FRAME_DARK", false), ("FRAME_FLAT", false)]));
        let shortest = self.control(sdk::EXPOSURE).map_or(0.0, |c| c.min as f64 / 1e6);
        let longest = self.control(sdk::EXPOSURE).map_or(3600.0, |c| c.max as f64 / 1e6);
        ctx.define(Property::number(d, "CCD_EXPOSURE", RW, &[("CCD_EXPOSURE_VALUE", "%.6g", 0.0, longest.max(shortest), 0.0)]));
        ctx.define(Property::switch(d, "CCD_ABORT_EXPOSURE", RW, AtMostOne, &[("ABORT", false)]));

        // Gain, offset and the other settings the camera offers, named as ZWO names them.
        let mut names = Vec::new();
        let mut values = Vec::new();
        for c in self.controls.clone() {
            if c.is_writable != 0 && !OWN.contains(&c.control) {
                let now = self.sdk.get(info.id, c.control).unwrap_or(c.default);
                names.push(sdk::text(&c.name));
                values.push((c.min as f64, c.max as f64, now as f64));
            }
        }
        let elements: Vec<_> = names.iter().zip(&values).map(|(n, &(min, max, now))| (n.as_str(), "%.f", min, max, now)).collect();
        ctx.define(Property::number(d, "CCD_CONTROLS", RW, &elements));

        if info.is_cooled != 0 {
            let (min, max) = self.control(sdk::TARGET_TEMP).map_or((-40.0, 30.0), |c| (c.min as f64, c.max as f64));
            ctx.define(Property::number(d, "CCD_TEMPERATURE", RW, &[("CCD_TEMPERATURE_VALUE", "%5.2f", min, max, 0.0)]));
            // Show the cooler as it is; connecting changes nothing.
            let on = self.sdk.get(info.id, sdk::COOLER_ON).is_ok_and(|v| v != 0);
            ctx.define(Property::switch(d, "CCD_COOLER", RW, OneOfMany, &[("COOLER_ON", on), ("COOLER_OFF", !on)]));
            ctx.define(Property::number(d, "CCD_COOLER_POWER", RO, &[("CCD_COOLER_VALUE", "%.f", 0.0, 100.0, 0.0)]));
        }
        if info.is_colour != 0 {
            const PATTERNS: [&str; 4] = ["RGGB", "BGGR", "GRBG", "GBRG"];
            ctx.define(Property::text(d, "CCD_CFA", RO, &[
                ("CFA_OFFSET_X", "0"), ("CFA_OFFSET_Y", "0"), ("CFA_TYPE", PATTERNS[(info.bayer_pattern as usize).min(3)]),
            ]));
        }
        ctx.define(Property::number(d, "SCOPE_INFO", RW, &[("FOCAL_LENGTH", "%g", 0.0, 20000.0, 0.0), ("APERTURE", "%g", 0.0, 5000.0, 0.0)]));
        ctx.define(Property::text(d, "ACTIVE_DEVICES", RW, &[("ACTIVE_TELESCOPE", &self.mount)]));
        ctx.define(Property::blob(d, "CCD1", &["CCD1"]));
        ctx.subscribe(&self.mount, "EQUATORIAL_EOD_COORD");
        self.read_temperature(ctx);
        ctx.message(d, format!("{} connected, {}-bit, ZWO SDK {}", sdk::text(&info.name), info.bit_depth, self.sdk.version()));
    }

    fn disconnect(&mut self, ctx: &mut Ctx) {
        if let Some(info) = self.info.take() {
            self.sdk.stop_exposure(info.id);
            self.sdk.close(info.id);
            ctx.unsubscribe(&self.mount, "EQUATORIAL_EOD_COORD");
        }
        (self.pending, self.target, self.pointing) = (None, None, None);
    }

    fn saved(&self) -> &'static [&'static str] {
        &["CCD_CONTROLS", "SCOPE_INFO", "ACTIVE_DEVICES"]
    }

    fn write(&mut self, ctx: &mut Ctx, property: &str, values: &Values) {
        let (d, Some(id)) = (self.name, self.id()) else { return };
        match property {
            "CCD_EXPOSURE" => {
                let Some(seconds) = values.number("CCD_EXPOSURE_VALUE") else { return };
                match self.expose(ctx, seconds) {
                    Ok(pending) => {
                        self.pending = Some(pending);
                        ctx.update(d, property, State::Busy, values);
                    }
                    Err((what, code)) => {
                        ctx.set_numbers(d, property, State::Alert, &[("CCD_EXPOSURE_VALUE", 0.0)]);
                        self.failed(ctx, what, code);
                    }
                }
            }
            "CCD_ABORT_EXPOSURE" => {
                self.sdk.stop_exposure(id);
                self.pending = None;
                ctx.set_numbers(d, "CCD_EXPOSURE", State::Idle, &[("CCD_EXPOSURE_VALUE", 0.0)]);
                ctx.set_switches(d, property, State::Ok, &[("ABORT", false)]);
            }
            "CCD_CONTROLS" => {
                let mut state = State::Ok;
                for (name, value) in values {
                    let control = self.controls.iter().find(|c| sdk::text(&c.name) == *name).map(|c| c.control);
                    if let (Some(control), Value::Number(v)) = (control, value)
                        && let Err(e) = self.sdk.set(id, control, v.round() as c_long)
                    {
                        state = State::Alert;
                        ctx.message(d, format!("[ERROR] Setting {name} failed (ZWO error {e})"));
                    }
                }
                ctx.update(d, property, state, values);
            }
            "CCD_TEMPERATURE" => {
                let Some(target) = values.number("CCD_TEMPERATURE_VALUE") else { return };
                let result = self
                    .sdk
                    .set(id, sdk::TARGET_TEMP, target.round() as c_long)
                    .and_then(|()| self.sdk.set(id, sdk::COOLER_ON, 1));
                match result {
                    Ok(()) => {
                        self.target = Some(target.round());
                        ctx.set_switches(d, "CCD_COOLER", State::Ok, &[("COOLER_ON", true), ("COOLER_OFF", false)]);
                        self.read_temperature(ctx);
                    }
                    Err(e) => self.failed(ctx, "Setting the temperature", e),
                }
            }
            "CCD_COOLER" => {
                let on = values.on("COOLER_ON");
                match self.sdk.set(id, sdk::COOLER_ON, c_long::from(on)) {
                    Ok(()) => {
                        if !on {
                            self.target = None;
                        }
                        ctx.update(d, property, State::Ok, values);
                    }
                    Err(e) => self.failed(ctx, "Switching the cooler", e),
                }
            }
            "ACTIVE_DEVICES" => {
                ctx.unsubscribe(&self.mount, "EQUATORIAL_EOD_COORD");
                ctx.update(d, property, State::Ok, values);
                self.mount = ctx.get(d, property).and_then(|p| p.text_value("ACTIVE_TELESCOPE")).unwrap_or(TELESCOPE).to_string();
                self.pointing = None;
                ctx.subscribe(&self.mount, "EQUATORIAL_EOD_COORD");
            }
            _ => ctx.update(d, property, State::Ok, values),
        }
    }

    fn snoop(&mut self, _ctx: &mut Ctx, p: &Property) {
        self.pointing = p.number_value("RA").zip(p.number_value("DEC"));
    }

    fn snoop_gone(&mut self, _ctx: &mut Ctx, _device: &str, _property: &str) {
        self.pointing = None;
    }

    fn tick(&mut self, ctx: &mut Ctx, dt: f64) {
        let (d, Some(id)) = (self.name, self.id()) else { return };
        self.since_temperature += dt;
        if self.since_temperature >= 1.0 {
            self.since_temperature = 0.0;
            self.read_temperature(ctx);
        }
        let Some(mut pending) = self.pending.take() else { return };
        match self.sdk.exposure_status(id) {
            Ok(sdk::EXPOSURE_WORKING) => {
                let before = pending.left.ceil();
                pending.left = (pending.left - dt).max(0.0);
                if pending.left.ceil() != before {
                    ctx.set_numbers(d, "CCD_EXPOSURE", State::Busy, &[("CCD_EXPOSURE_VALUE", pending.left)]);
                }
                self.pending = Some(pending);
            }
            Ok(sdk::EXPOSURE_SUCCESS) => match self.deliver(ctx, &pending) {
                Ok(()) => ctx.set_numbers(d, "CCD_EXPOSURE", State::Ok, &[("CCD_EXPOSURE_VALUE", 0.0)]),
                Err(e) => {
                    ctx.set_numbers(d, "CCD_EXPOSURE", State::Alert, &[("CCD_EXPOSURE_VALUE", 0.0)]);
                    self.failed(ctx, "Reading the image", e);
                }
            },
            status => {
                ctx.set_numbers(d, "CCD_EXPOSURE", State::Alert, &[("CCD_EXPOSURE_VALUE", 0.0)]);
                match status {
                    Err(e) => self.failed(ctx, "The exposure", e),
                    Ok(_) => ctx.message(d, "[ERROR] The camera reports that the exposure failed"),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeCameras;

    fn connected() -> (Simple<AsiCamera>, Ctx, &'static str) {
        let mut sdk = FakeCameras::default();
        let name = device_name(&mut sdk, true);
        let mut driver = Simple::new(AsiCamera::new(Box::new(sdk), name));
        let mut ctx = Ctx::default();
        driver.start(&mut ctx);
        write(&mut driver, &mut ctx, name, "CONNECTION", &[("CONNECT", Value::Switch(true))]);
        (driver, ctx, name)
    }

    fn write(d: &mut Simple<AsiCamera>, ctx: &mut Ctx, name: &str, property: &str, values: &[(&str, Value)]) {
        let values: Values = values.iter().map(|(n, v)| (n.to_string(), v.clone())).collect();
        ctx.get(name, property).expect("defined").validate(&values).expect("acceptable");
        d.write(ctx, name, property, &values);
    }

    fn state(ctx: &Ctx, name: &str, property: &str) -> State {
        ctx.get(name, property).expect("defined").state
    }

    #[test]
    fn exposes_a_binned_subframe_within_the_sdk_rules() {
        let (mut d, mut ctx, name) = connected();
        assert_eq!(name, "ZWO CCD ASI183MM Pro (simulated)");
        assert_eq!(ctx.number(name, "CCD_INFO", "CCD_MAX_X"), 5496.0);
        assert!(ctx.get(name, "CCD_CFA").is_none());
        let n = Value::Number;
        write(&mut d, &mut ctx, name, "CCD_BINNING", &[("HOR_BIN", n(2.0)), ("VER_BIN", n(2.0))]);
        // Odd sizes, which the SDK would refuse as they stand.
        write(&mut d, &mut ctx, name, "CCD_FRAME", &[("X", n(11.0)), ("Y", n(7.0)), ("WIDTH", n(1003.0)), ("HEIGHT", n(501.0))]);
        write(&mut d, &mut ctx, name, "CCD_EXPOSURE", &[("CCD_EXPOSURE_VALUE", n(0.001))]);
        assert_eq!(state(&ctx, name, "CCD_EXPOSURE"), State::Busy);
        std::thread::sleep(std::time::Duration::from_millis(5));
        d.tick(&mut ctx, 0.1);
        assert_eq!(state(&ctx, name, "CCD_EXPOSURE"), State::Ok);
    }

    #[test]
    fn cooling_is_only_started_on_request() {
        let (mut d, mut ctx, name) = connected();
        assert!(ctx.is_on(name, "CCD_COOLER", "COOLER_OFF"), "connecting leaves the cooler alone");
        write(&mut d, &mut ctx, name, "CCD_TEMPERATURE", &[("CCD_TEMPERATURE_VALUE", Value::Number(15.0))]);
        assert_eq!(state(&ctx, name, "CCD_TEMPERATURE"), State::Busy);
        (0..80).for_each(|_| d.tick(&mut ctx, 0.1));
        assert_eq!(state(&ctx, name, "CCD_TEMPERATURE"), State::Ok);
        assert_eq!(ctx.number(name, "CCD_TEMPERATURE", "CCD_TEMPERATURE_VALUE"), 15.0);
    }

    #[test]
    fn a_pulled_cable_disconnects_and_reconnects() {
        let mut sdk = FakeCameras::default();
        let name = device_name(&mut sdk, false);
        let mut camera = AsiCamera::new(Box::new(sdk), name);
        camera.open().unwrap();
        let mut ctx = Ctx::default();
        ctx.define_device(name, interface::CCD, "indi_asi_ccd");
        ctx.set_switches(name, "CONNECTION", State::Ok, &[("CONNECT", true)]);
        camera.connect(&mut ctx);
        camera.failed(&mut ctx, "Test", sdk::ERROR_CAMERA_REMOVED);
        assert_eq!(state(&ctx, name, "CONNECTION"), State::Alert);
        assert!(ctx.get(name, "CCD_INFO").is_none());
        camera.open().expect("opens again");
    }
}
