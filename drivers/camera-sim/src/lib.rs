//! Camera simulator (SDD 5.3): one program, started as the main camera or the guide camera.

use quantum_driver::*;
use quantum_sky::catalogue::FileCatalogue;
use quantum_sky::epoch::{centuries, to_j2000};
use quantum_sky::fits::{Card, timestamp, write_u16};
use quantum_sky::render::{Exposure, Frame, Optics, render};
use quantum_sky::{StarCatalogue, SyntheticSky};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct Profile {
    pub device: &'static str,
    pub exec: &'static str,
    pub width: usize,
    pub height: usize,
    pub pixel_um: f64,
    pub focal_length_mm: f64,
    pub aperture_mm: f64,
}

pub const MAIN: Profile = Profile {
    device: "CCD Simulator", exec: "indi_simulator_ccd",
    width: 3008, height: 3008, pixel_um: 3.76, focal_length_mm: 400.0, aperture_mm: 62.0,
};
pub const GUIDE: Profile = Profile {
    device: "Guide Simulator", exec: "indi_simulator_guide",
    width: 752, height: 580, pixel_um: 4.65, focal_length_mm: 240.0, aperture_mm: 60.0,
};

const MOUNT: &str = "Telescope Simulator";
const SEEING_ARCSEC: f64 = 2.8;
const CATALOGUE: &str = "tycho2.qstars";

/// `QUANTUM_STARS`, or the catalogue installed beside the program.
fn catalogue_path() -> Option<PathBuf> {
    std::env::var_os("QUANTUM_STARS")
        .map(PathBuf::from)
        .or_else(|| Some(std::env::current_exe().ok()?.parent()?.join(CATALOGUE)))
}

fn load_sky() -> (Box<dyn StarCatalogue>, Option<String>) {
    let loaded = catalogue_path()
        .ok_or_else(|| "no catalogue location".to_string())
        .and_then(|p| FileCatalogue::open(&p).map_err(|e| format!("{}: {e}", p.display())));
    match loaded {
        Ok(catalogue) => (Box::new(catalogue), None),
        Err(e) => (Box::new(SyntheticSky), Some(format!("[WARNING] Star catalogue not loaded ({e}); images show an invented sky and cannot be plate solved"))),
    }
}

struct Pending {
    left: f64,
    seconds: f64,
    started: SystemTime,
}

struct Camera {
    profile: Profile,
    /// Where the telescope points, degrees. `None` until it has been seen.
    pointing: Option<(f64, f64)>,
    pending: Option<Pending>,
    frames: u64,
    sky: Box<dyn StarCatalogue>,
    /// Why the invented sky is in use, if it is.
    sky_warning: Option<String>,
}

pub fn start(profile: Profile) -> Result<(), Error> {
    let (sky, sky_warning) = load_sky();
    run(Camera { profile, pointing: None, pending: None, frames: 0, sky, sky_warning })
}

const CONNECTED: [&str; 10] = [
    "CCD_INFO", "CCD_FRAME", "CCD_BINNING", "CCD_FRAME_TYPE", "CCD_EXPOSURE", "CCD_ABORT_EXPOSURE",
    "CCD_TEMPERATURE", "SCOPE_INFO", "ACTIVE_DEVICES", "CCD1",
];

impl Camera {
    fn define_connected(&self, ctx: &mut Ctx) {
        use Perm::{ReadOnly as RO, ReadWrite as RW};
        use Rule::{AtMostOne, OneOfMany};
        let p = &self.profile;
        let (d, w, h) = (p.device, p.width as f64, p.height as f64);
        ctx.define(Property::number(d, "CCD_INFO", RO, &[
            ("CCD_MAX_X", "%.f", 0.0, w, w), ("CCD_MAX_Y", "%.f", 0.0, h, h),
            ("CCD_PIXEL_SIZE", "%.2f", 0.0, 40.0, p.pixel_um),
            ("CCD_PIXEL_SIZE_X", "%.2f", 0.0, 40.0, p.pixel_um),
            ("CCD_PIXEL_SIZE_Y", "%.2f", 0.0, 40.0, p.pixel_um),
            ("CCD_BITSPERPIXEL", "%.f", 8.0, 64.0, 16.0),
        ]));
        ctx.define(Property::number(d, "CCD_FRAME", RW, &[
            ("X", "%.f", 0.0, w - 1.0, 0.0), ("Y", "%.f", 0.0, h - 1.0, 0.0),
            ("WIDTH", "%.f", 1.0, w, w), ("HEIGHT", "%.f", 1.0, h, h),
        ]));
        ctx.define(Property::number(d, "CCD_BINNING", RW, &[("HOR_BIN", "%.f", 1.0, 4.0, 1.0), ("VER_BIN", "%.f", 1.0, 4.0, 1.0)]));
        ctx.define(Property::switch(d, "CCD_FRAME_TYPE", RW, OneOfMany,
            &[("FRAME_LIGHT", true), ("FRAME_BIAS", false), ("FRAME_DARK", false), ("FRAME_FLAT", false)]));
        ctx.define(Property::number(d, "CCD_EXPOSURE", RW, &[("CCD_EXPOSURE_VALUE", "%5.2f", 0.0, 3600.0, 0.0)]));
        ctx.define(Property::switch(d, "CCD_ABORT_EXPOSURE", RW, AtMostOne, &[("ABORT", false)]));
        ctx.define(Property::number(d, "CCD_TEMPERATURE", RW, &[("CCD_TEMPERATURE_VALUE", "%5.2f", -50.0, 50.0, 20.0)]));
        ctx.define(Property::number(d, "SCOPE_INFO", RW, &[
            ("FOCAL_LENGTH", "%g", 10.0, 20000.0, p.focal_length_mm), ("APERTURE", "%g", 10.0, 5000.0, p.aperture_mm),
        ]));
        ctx.define(Property::text(d, "ACTIVE_DEVICES", RW, &[("ACTIVE_TELESCOPE", MOUNT)]));
        ctx.define(Property::blob(d, "CCD1", &["CCD1"]));
        ctx.subscribe(MOUNT, "EQUATORIAL_EOD_COORD");
    }

    fn expose(&mut self, ctx: &mut Ctx, pending: Pending) {
        let d = self.profile.device;
        let number = |p: &str, e: &str| ctx.number(d, p, e);
        // Binning applies to both axes equally in this simulator.
        let binning = number("CCD_BINNING", "HOR_BIN").max(1.0) as usize;
        let (full_w, full_h) = (self.profile.width / binning, self.profile.height / binning);
        let x = (number("CCD_FRAME", "X") as usize / binning).min(full_w - 1);
        let y = (number("CCD_FRAME", "Y") as usize / binning).min(full_h - 1);
        let frame = Frame {
            x, y,
            width: (number("CCD_FRAME", "WIDTH") as usize / binning).clamp(1, full_w - x),
            height: (number("CCD_FRAME", "HEIGHT") as usize / binning).clamp(1, full_h - y),
            binning,
            sensor_width: self.profile.width,
            sensor_height: self.profile.height,
        };
        let optics = Optics {
            focal_length_mm: number("SCOPE_INFO", "FOCAL_LENGTH"),
            aperture_mm: number("SCOPE_INFO", "APERTURE"),
            pixel_um: self.profile.pixel_um,
        };
        let temperature = number("CCD_TEMPERATURE", "CCD_TEMPERATURE_VALUE");
        let kind = ["Light", "Bias", "Dark", "Flat"]
            .into_iter()
            .find(|k| ctx.is_on(d, "CCD_FRAME_TYPE", &format!("FRAME_{}", k.to_uppercase())))
            .unwrap_or("Light");
        if kind == "Light" && self.pointing.is_none() {
            ctx.message(d, "[WARNING] No telescope seen; rendering the sky at RA 0, Dec 0");
        }
        if let Some(warning) = &self.sky_warning {
            ctx.message(d, warning);
        }
        // The mount reports coordinates of date; the catalogue and the header use J2000.
        let (ra, dec) = self.pointing.unwrap_or((0.0, 0.0));
        let seconds_since_1970 = pending.started.duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        let (ra, dec) = to_j2000(ra, dec, centuries(seconds_since_1970));
        self.frames += 1;
        let exposure = Exposure {
            ra, dec, seconds: pending.seconds, fwhm_arcsec: SEEING_ARCSEC, light: kind == "Light",
            seed: self.frames ^ (u64::from(std::process::id()) << 32),
        };
        let image = render(self.sky.as_ref(), &optics, &frame, &exposure);
        let date = timestamp(pending.started);
        let fits = write_u16(frame.width, frame.height, &image, &[
            Card::Number("EXPTIME", pending.seconds),
            Card::Text("FRAME", kind),
            Card::Text("IMAGETYP", &format!("{kind} Frame")),
            Card::Integer("XBINNING", binning as i64),
            Card::Integer("YBINNING", binning as i64),
            Card::Number("XPIXSZ", self.profile.pixel_um * binning as f64),
            Card::Number("YPIXSZ", self.profile.pixel_um * binning as f64),
            Card::Number("FOCALLEN", optics.focal_length_mm),
            Card::Number("APTDIA", optics.aperture_mm),
            Card::Number("CCD-TEMP", temperature),
            Card::Number("RA", ra),
            Card::Number("DEC", dec),
            Card::Number("EQUINOX", 2000.0),
            Card::Text("INSTRUME", d),
            Card::Text("DATE-OBS", &date),
            Card::Text("SWCREATE", if self.sky_warning.is_some() { "Quantum (invented sky)" } else { "Quantum (Tycho-2)" }),
        ]);
        ctx.blob(d, "CCD1", "CCD1", ".fits", fits);
        ctx.set_numbers(d, "CCD_EXPOSURE", State::Ok, &[("CCD_EXPOSURE_VALUE", 0.0)]);
    }
}

impl Driver for Camera {
    fn name(&self) -> &str {
        self.profile.exec
    }

    fn start(&mut self, ctx: &mut Ctx) {
        ctx.define_device(self.profile.device, interface::CCD, self.profile.exec);
    }

    fn write(&mut self, ctx: &mut Ctx, device: &str, property: &str, values: &Values) {
        match property {
            "CONNECTION" => match ctx.connection(device, values) {
                Some(true) => self.define_connected(ctx),
                Some(false) => {
                    self.pending = None;
                    self.pointing = None;
                    ctx.unsubscribe(MOUNT, "EQUATORIAL_EOD_COORD");
                    CONNECTED.iter().for_each(|p| ctx.delete(device, p));
                }
                None => {}
            },
            "CCD_EXPOSURE" => {
                if let Some((_, Value::Number(seconds))) = values.first() {
                    self.pending = Some(Pending { left: *seconds, seconds: *seconds, started: SystemTime::now() });
                    ctx.update(device, property, State::Busy, values);
                }
            }
            "CCD_ABORT_EXPOSURE" => {
                self.pending = None;
                ctx.set_numbers(device, "CCD_EXPOSURE", State::Idle, &[("CCD_EXPOSURE_VALUE", 0.0)]);
                ctx.set_switches(device, property, State::Ok, &[("ABORT", false)]);
            }
            _ => ctx.update(device, property, State::Ok, values),
        }
    }

    fn snoop(&mut self, _ctx: &mut Ctx, p: &Property) {
        if let (Some(ra), Some(dec)) = (p.number_value("RA"), p.number_value("DEC")) {
            self.pointing = Some((ra * 15.0, dec));
        }
    }

    fn snoop_gone(&mut self, _ctx: &mut Ctx, _device: &str, _property: &str) {
        self.pointing = None;
    }

    fn tick(&mut self, ctx: &mut Ctx, dt: f64) {
        let Some(pending) = &mut self.pending else { return };
        let before = pending.left.ceil();
        pending.left -= dt;
        if pending.left <= 0.0 {
            let pending = self.pending.take().expect("present");
            self.expose(ctx, pending);
        } else if pending.left.ceil() != before {
            let left = pending.left;
            ctx.set_numbers(self.profile.device, "CCD_EXPOSURE", State::Busy, &[("CCD_EXPOSURE_VALUE", left)]);
        }
    }
}
