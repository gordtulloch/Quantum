//! Camera simulator (SDD 5.3): one program, started as the main camera or the guide camera.
//!
//! The image follows the other simulators: the telescope's true position and, for the main
//! camera, the focuser, filter wheel, rotator and light panel.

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
    /// The guide camera has a guide port and takes no accessories.
    pub guider: bool,
    /// Has a colour filter array, which the user can switch off.
    pub colour: bool,
}

/// The sensor of a ZWO ASI533 behind a 62 mm, 400 mm refractor.
pub const MAIN: Profile = Profile {
    device: "CCD Simulator", exec: "indi_simulator_ccd",
    width: 3008, height: 3008, pixel_um: 3.76, focal_length_mm: 400.0, aperture_mm: 62.0, guider: false, colour: true,
};
pub const GUIDE: Profile = Profile {
    device: "Guide Simulator", exec: "indi_simulator_guide",
    width: 752, height: 580, pixel_um: 4.65, focal_length_mm: 240.0, aperture_mm: 60.0, guider: true, colour: false,
};

const SEEING_ARCSEC: f64 = 2.8;
const CATALOGUE: &str = "tycho2.qstars";
const GAIA_CREDIT: &str = "Star data: ESA Gaia DR3 (ESA/Gaia/DPAC), CC BY-NC 3.0 IGO, non-commercial use only";
const AMBIENT: f64 = 20.0;
/// Degrees Celsius per second.
const COOLING_RATE: f64 = 1.0;
/// Half sidereal, arc seconds per second.
const GUIDE_RATE: f64 = 7.52;
/// Counts per second per pixel from the light panel at full brightness.
const PANEL_FULL: f64 = 40_000.0;

const FOCUSER: &str = "Focuser Simulator";
const WHEEL: &str = "Filter Simulator";
const ROTATOR: &str = "Rotator Simulator";
const PANEL: &str = "Light Panel Simulator";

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

/// `QUANTUM_GAIA`, or where `quantum-gaia` puts its download.
fn gaia_path() -> Option<PathBuf> {
    std::env::var_os("QUANTUM_GAIA")
        .map(PathBuf::from)
        .or_else(|| Some(quantum_platform::config_dir()?.join("gaia.qstars")))
}

/// What the red, green and blue pixels of a colour sensor receive through a filter.
fn colour_passband(filter: &str) -> [f64; 3] {
    match filter.to_ascii_lowercase().as_str() {
        "red" | "r" => [1.0, 0.08, 0.03],
        "green" | "g" => [0.1, 1.0, 0.2],
        "blue" | "b" => [0.03, 0.15, 1.0],
        "h_alpha" | "ha" | "sii" => [0.03, 0.003, 0.002],
        "oiii" => [0.001, 0.025, 0.02],
        "lpr" => [0.7; 3],
        _ => [1.0; 3],
    }
}

/// Fraction of starlight a filter passes to a monochrome sensor, judged by its name.
fn throughput(filter: &str) -> f64 {
    let name = filter.to_ascii_lowercase();
    if ["alpha", "h_a", "ha", "oiii", "sii"].iter().any(|n| name == *n || (n.len() > 2 && name.contains(n))) {
        0.03
    } else if ["red", "green", "blue", "r", "g", "b"].contains(&name.as_str()) {
        0.33
    } else if name == "lpr" {
        0.7
    } else {
        1.0
    }
}

struct Pending {
    left: f64,
    seconds: f64,
    started: SystemTime,
}

/// What the camera has learnt about the other devices.
#[derive(Default)]
struct Observatory {
    /// Where the telescope says it points, degrees.
    reported: Option<(f64, f64)>,
    /// Where it really points, tracking errors included.
    true_position: Option<(f64, f64)>,
    focus: Option<f64>,
    slot: Option<usize>,
    filter_names: Vec<String>,
    rotation: f64,
    panel_on: bool,
    panel_level: f64,
    /// Guide camera port: how far it has moved the view, arc seconds (east, north).
    offset: (f64, f64),
}

struct Camera {
    profile: Profile,
    seen: Observatory,
    pending: Option<Pending>,
    /// Seconds left of guide pulses, signed: (east, north).
    guiding: (f64, f64),
    publish_offset_needed: bool,
    cooling_to: Option<f64>,
    frames: u64,
    sky: Box<dyn StarCatalogue>,
    /// Loaded when first chosen.
    gaia: Option<FileCatalogue>,
    /// Why the invented sky is in use, if it is.
    sky_warning: Option<String>,
}

pub fn start(profile: Profile) -> Result<(), Error> {
    let (sky, sky_warning) = load_sky();
    run_device(Camera::new(profile, sky, sky_warning))
}

impl Camera {
    fn new(profile: Profile, sky: Box<dyn StarCatalogue>, sky_warning: Option<String>) -> Self {
        Camera {
            profile, seen: Observatory::default(), pending: None, guiding: (0.0, 0.0), publish_offset_needed: false,
            cooling_to: None, frames: 0, sky, gaia: None, sky_warning,
        }
    }

    fn subscriptions(&self, ctx: &Ctx) -> Vec<(String, &'static str)> {
        let d = self.profile.device;
        let active = |element: &str, fallback: &str| {
            ctx.get(d, "ACTIVE_DEVICES").and_then(|p| p.text_value(element)).unwrap_or(fallback).to_string()
        };
        let mount = active("ACTIVE_TELESCOPE", "Telescope Simulator");
        let mut list = vec![(mount.clone(), "EQUATORIAL_EOD_COORD"), (mount, "SIM_TRUE_COORD")];
        if !self.profile.guider {
            let wheel = active("ACTIVE_FILTER", WHEEL);
            list.extend([
                (active("ACTIVE_FOCUSER", FOCUSER), "ABS_FOCUS_POSITION"),
                (wheel.clone(), "FILTER_SLOT"),
                (wheel, "FILTER_NAME"),
                (active("ACTIVE_ROTATOR", ROTATOR), "ABS_ROTATOR_ANGLE"),
                (PANEL.to_string(), "FLAT_LIGHT_CONTROL"),
                (PANEL.to_string(), "FLAT_LIGHT_INTENSITY"),
                (GUIDE.device.to_string(), "SIM_GUIDE_OFFSET"),
            ]);
        }
        list
    }

    fn pointing(&self) -> Option<(f64, f64)> {
        let (ra, dec) = self.seen.true_position.or(self.seen.reported)?;
        let (east, north) = self.seen.offset;
        let dec = (dec + north / 3600.0).clamp(-90.0, 90.0);
        Some(((ra + east / 3600.0 / dec.to_radians().cos().max(0.01)).rem_euclid(360.0), dec))
    }

    fn filter(&self) -> Option<&str> {
        self.seen.filter_names.get(self.seen.slot?.checked_sub(1)?).map(String::as_str)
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
        let (gain, offset) = (number("CCD_GAIN", "GAIN"), number("CCD_OFFSET", "OFFSET"));
        // Stars are sharpest at the best focuser position.
        let defocus = self.seen.focus.map_or(0.0, |position| {
            number("SIM_FOCUS", "ARCSEC_PER_STEP") * (position - number("SIM_FOCUS", "BEST_POSITION"))
        });
        let kind = ["Light", "Bias", "Dark", "Flat"]
            .into_iter()
            .find(|k| ctx.is_on(d, "CCD_FRAME_TYPE", &format!("FRAME_{}", k.to_uppercase())))
            .unwrap_or("Light");
        if kind == "Light" && self.pointing().is_none() {
            ctx.message(d, "[WARNING] No telescope seen; rendering the sky at RA 0, Dec 0");
        }
        if let Some(warning) = &self.sky_warning {
            ctx.message(d, warning);
        }
        // The mount reports coordinates of date; the catalogue and the header use J2000.
        let (ra, dec) = self.pointing().unwrap_or((0.0, 0.0));
        let since_1970 = pending.started.duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        let (ra, dec) = to_j2000(ra, dec, centuries(since_1970));
        self.frames += 1;
        let seconds = if kind == "Bias" { 0.0 } else { pending.seconds };
        let bayer = self.profile.colour && ctx.is_on(d, "SIM_SENSOR", "SENSOR_COLOUR");
        let exposure = Exposure {
            ra, dec,
            bayer: bayer.then(|| self.filter().map_or([1.0; 3], colour_passband)),
            rotation: self.seen.rotation,
            seconds,
            fwhm_arcsec: SEEING_ARCSEC.hypot(defocus).min(60.0),
            light: kind == "Light" || kind == "Flat",
            throughput: self.filter().map_or(1.0, throughput),
            panel_rate: if self.seen.panel_on { PANEL_FULL * self.seen.panel_level / 255.0 } else { 0.0 },
            dark_rate: 0.3 * 2f64.powf((temperature - AMBIENT) / 6.0),
            // Gain is in tenths of a decibel, as on ZWO cameras; 100 is unity here.
            gain: 10f64.powf((gain - 100.0) / 200.0),
            bias: offset * 10.0,
            seed: self.frames ^ (u64::from(std::process::id()) << 32),
        };
        // Gaia if chosen and it covers this field; a partial download does not cover everything.
        let gaia = self.gaia.as_ref().filter(|g| {
            ctx.is_on(d, "SIM_CATALOGUE", "CATALOGUE_GAIA") && !g.cone(ra, dec, 0.5, 16.0).is_empty()
        });
        let source = match (gaia, self.sky_warning.is_some()) {
            (Some(_), _) => "Quantum (Gaia DR3: ESA/Gaia/DPAC)",
            (None, false) => "Quantum (Tycho-2)",
            (None, true) => "Quantum (invented sky)",
        };
        let sky: &dyn StarCatalogue = match gaia {
            Some(gaia) => gaia,
            None => self.sky.as_ref(),
        };
        // A flat without a panel is a twilight sky: no stars.
        let image = if kind == "Flat" && !self.seen.panel_on {
            render(&NoStars, &optics, &frame, &exposure)
        } else {
            render(sky, &optics, &frame, &exposure)
        };
        let date = timestamp(pending.started);
        let mut cards = vec![
            Card::Number("EXPTIME", pending.seconds),
            Card::Text("FRAME", kind),
            Card::Integer("XBINNING", binning as i64),
            Card::Integer("YBINNING", binning as i64),
            Card::Number("XPIXSZ", self.profile.pixel_um * binning as f64),
            Card::Number("YPIXSZ", self.profile.pixel_um * binning as f64),
            Card::Number("FOCALLEN", optics.focal_length_mm),
            Card::Number("APTDIA", optics.aperture_mm),
            Card::Number("GAIN", gain),
            Card::Number("OFFSET", offset),
            Card::Number("CCD-TEMP", temperature),
            Card::Number("RA", ra),
            Card::Number("DEC", dec),
            Card::Number("EQUINOX", 2000.0),
            Card::Number("ROTATANG", self.seen.rotation),
            Card::Text("INSTRUME", d),
            Card::Text("DATE-OBS", &date),
            Card::Text("SWCREATE", source),
        ];
        if bayer && binning == 1 {
            cards.push(Card::Text("BAYERPAT", "RGGB"));
            // A subframe starting on an odd row or column shifts the pattern.
            cards.push(Card::Integer("XBAYROFF", (frame.x % 2) as i64));
            cards.push(Card::Integer("YBAYROFF", (frame.y % 2) as i64));
        }
        let image_type = format!("{kind} Frame");
        cards.push(Card::Text("IMAGETYP", &image_type));
        if let Some(filter) = self.filter() {
            cards.push(Card::Text("FILTER", filter));
        }
        if let Some(position) = self.seen.focus {
            cards.push(Card::Number("FOCUSPOS", position));
        }
        let fits = write_u16(frame.width, frame.height, &image, &cards);
        ctx.blob(d, "CCD1", "CCD1", ".fits", fits);
        ctx.set_numbers(d, "CCD_EXPOSURE", State::Ok, &[("CCD_EXPOSURE_VALUE", 0.0)]);
    }

    fn define_cfa(&self, ctx: &mut Ctx) {
        ctx.define(Property::text(self.profile.device, "CCD_CFA", Perm::ReadOnly,
            &[("CFA_OFFSET_X", "0"), ("CFA_OFFSET_Y", "0"), ("CFA_TYPE", "RGGB")]));
    }

    fn choose_catalogue(&mut self, ctx: &mut Ctx, values: &Values) {
        let d = self.profile.device;
        if values.on("CATALOGUE_GAIA") && self.gaia.is_none() {
            let loaded = gaia_path()
                .ok_or_else(|| "no configuration folder".to_string())
                .and_then(|p| FileCatalogue::open(&p).map_err(|e| format!("{}: {e}", p.display())));
            match loaded {
                Ok(catalogue) => self.gaia = Some(catalogue),
                Err(e) => {
                    ctx.message(d, format!("[ERROR] No Gaia data ({e}). Run quantum-gaia to download it"));
                    ctx.set_switches(d, "SIM_CATALOGUE", State::Alert, &[("CATALOGUE_TYCHO", true)]);
                    return;
                }
            }
        }
        ctx.update(d, "SIM_CATALOGUE", State::Ok, values);
        if values.on("CATALOGUE_GAIA") {
            ctx.message(d, GAIA_CREDIT);
        }
    }

    fn publish_offset(&self, ctx: &mut Ctx) {
        let (east, north) = self.seen.offset;
        ctx.set_numbers(self.profile.device, "SIM_GUIDE_OFFSET", State::Ok, &[("EAST", east), ("NORTH", north)]);
    }

    fn tick_cooling(&mut self, ctx: &mut Ctx, dt: f64) {
        let d = self.profile.device;
        let cooling = ctx.is_on(d, "CCD_COOLER", "COOLER_ON");
        let now = ctx.number(d, "CCD_TEMPERATURE", "CCD_TEMPERATURE_VALUE");
        let target = if cooling { self.cooling_to.unwrap_or(now) } else { AMBIENT };
        if now == target {
            return;
        }
        let next = now + (target - now).clamp(-COOLING_RATE * dt, COOLING_RATE * dt);
        let state = if next == target { State::Ok } else { State::Busy };
        ctx.set_numbers(d, "CCD_TEMPERATURE", state, &[("CCD_TEMPERATURE_VALUE", next)]);
        let power = if cooling { ((AMBIENT - next) / 60.0 * 100.0).clamp(0.0, 100.0) } else { 0.0 };
        ctx.set_numbers(d, "CCD_COOLER_POWER", State::Ok, &[("CCD_COOLER_VALUE", power)]);
    }
}

struct NoStars;

impl StarCatalogue for NoStars {
    fn cone(&self, _ra: f64, _dec: f64, _radius: f64, _faintest: f64) -> Vec<quantum_sky::Star> {
        Vec::new()
    }
}

impl Device for Camera {
    fn name(&self) -> &'static str {
        self.profile.device
    }

    fn exec(&self) -> &'static str {
        self.profile.exec
    }

    fn interface(&self) -> u32 {
        interface::CCD | if self.profile.guider { interface::GUIDER } else { 0 }
    }

    fn connect(&mut self, ctx: &mut Ctx) {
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
        ctx.define(Property::number(d, "CCD_GAIN", RW, &[("GAIN", "%.f", 0.0, 600.0, 100.0)]));
        ctx.define(Property::number(d, "CCD_OFFSET", RW, &[("OFFSET", "%.f", 0.0, 1000.0, 100.0)]));
        ctx.define(Property::number(d, "CCD_TEMPERATURE", RW, &[("CCD_TEMPERATURE_VALUE", "%5.2f", -50.0, 50.0, AMBIENT)]));
        ctx.define(Property::switch(d, "CCD_COOLER", RW, OneOfMany, &[("COOLER_ON", false), ("COOLER_OFF", true)]));
        ctx.define(Property::number(d, "CCD_COOLER_POWER", RO, &[("CCD_COOLER_VALUE", "%.f", 0.0, 100.0, 0.0)]));
        ctx.define(Property::number(d, "SCOPE_INFO", RW, &[
            ("FOCAL_LENGTH", "%g", 10.0, 20000.0, p.focal_length_mm), ("APERTURE", "%g", 10.0, 5000.0, p.aperture_mm),
        ]));
        ctx.define(Property::text(d, "ACTIVE_DEVICES", RW, &[
            ("ACTIVE_TELESCOPE", "Telescope Simulator"), ("ACTIVE_ROTATOR", ROTATOR),
            ("ACTIVE_FOCUSER", FOCUSER), ("ACTIVE_FILTER", WHEEL),
        ]));
        ctx.define(Property::blob(d, "CCD1", &["CCD1"]));
        ctx.define(Property::switch(d, "SIM_CATALOGUE", RW, OneOfMany, &[("CATALOGUE_TYCHO", true), ("CATALOGUE_GAIA", false)]));
        if p.colour {
            ctx.define(Property::switch(d, "SIM_SENSOR", RW, OneOfMany, &[("SENSOR_COLOUR", true), ("SENSOR_MONO", false)]));
            self.define_cfa(ctx);
        }
        if p.guider {
            ctx.define(Property::number(d, "TELESCOPE_TIMED_GUIDE_NS", RW, &[
                ("TIMED_GUIDE_N", "%g", 0.0, 60000.0, 0.0), ("TIMED_GUIDE_S", "%g", 0.0, 60000.0, 0.0),
            ]));
            ctx.define(Property::number(d, "TELESCOPE_TIMED_GUIDE_WE", RW, &[
                ("TIMED_GUIDE_W", "%g", 0.0, 60000.0, 0.0), ("TIMED_GUIDE_E", "%g", 0.0, 60000.0, 0.0),
            ]));
            ctx.define(Property::number(d, "SIM_GUIDE_OFFSET", RO, &[
                ("EAST", "%.2f", 0.0, 0.0, 0.0), ("NORTH", "%.2f", 0.0, 0.0, 0.0),
            ]));
        } else {
            ctx.define(Property::number(d, "SIM_FOCUS", RW, &[
                ("BEST_POSITION", "%.f", 0.0, 100_000.0, 50_000.0), ("ARCSEC_PER_STEP", "%g", 0.0, 1.0, 0.002),
            ]));
        }
        for (device, property) in self.subscriptions(ctx) {
            ctx.subscribe(&device, property);
        }
    }

    fn disconnect(&mut self, ctx: &mut Ctx) {
        for (device, property) in self.subscriptions(ctx) {
            ctx.unsubscribe(&device, property);
        }
        self.pending = None;
        self.cooling_to = None;
        self.guiding = (0.0, 0.0);
        self.seen = Observatory::default();
    }

    fn saved(&self) -> &'static [&'static str] {
        &["SCOPE_INFO", "ACTIVE_DEVICES", "SIM_FOCUS", "CCD_GAIN", "CCD_OFFSET", "SIM_SENSOR", "SIM_CATALOGUE"]
    }

    fn write(&mut self, ctx: &mut Ctx, property: &str, values: &Values) {
        let d = self.profile.device;
        match property {
            "CCD_EXPOSURE" => {
                if let Some(seconds) = values.number("CCD_EXPOSURE_VALUE") {
                    self.pending = Some(Pending { left: seconds, seconds, started: SystemTime::now() });
                    ctx.update(d, property, State::Busy, values);
                }
            }
            "CCD_ABORT_EXPOSURE" => {
                self.pending = None;
                ctx.set_numbers(d, "CCD_EXPOSURE", State::Idle, &[("CCD_EXPOSURE_VALUE", 0.0)]);
                ctx.set_switches(d, property, State::Ok, &[("ABORT", false)]);
            }
            "CCD_TEMPERATURE" => {
                // Asking for a temperature switches the cooler on; it is reached gradually.
                if let Some(target) = values.number("CCD_TEMPERATURE_VALUE") {
                    self.cooling_to = Some(target);
                    ctx.set_switches(d, "CCD_COOLER", State::Ok, &[("COOLER_ON", true), ("COOLER_OFF", false)]);
                    let now = ctx.number(d, property, "CCD_TEMPERATURE_VALUE");
                    ctx.set_numbers(d, property, State::Busy, &[("CCD_TEMPERATURE_VALUE", now)]);
                }
            }
            "TELESCOPE_TIMED_GUIDE_NS" => {
                let ms = values.number("TIMED_GUIDE_N").unwrap_or(0.0) - values.number("TIMED_GUIDE_S").unwrap_or(0.0);
                self.guiding.1 = ms / 1000.0;
                ctx.update(d, property, State::Busy, values);
            }
            "TELESCOPE_TIMED_GUIDE_WE" => {
                let ms = values.number("TIMED_GUIDE_E").unwrap_or(0.0) - values.number("TIMED_GUIDE_W").unwrap_or(0.0);
                self.guiding.0 = ms / 1000.0;
                ctx.update(d, property, State::Busy, values);
            }
            "SIM_CATALOGUE" => self.choose_catalogue(ctx, values),
            "SIM_SENSOR" => {
                ctx.update(d, property, State::Ok, values);
                if values.on("SENSOR_MONO") {
                    ctx.delete(d, "CCD_CFA");
                } else {
                    self.define_cfa(ctx);
                }
            }
            "ACTIVE_DEVICES" => {
                for (device, name) in self.subscriptions(ctx) {
                    ctx.unsubscribe(&device, name);
                }
                self.seen = Observatory::default();
                ctx.update(d, property, State::Ok, values);
                for (device, name) in self.subscriptions(ctx) {
                    ctx.subscribe(&device, name);
                }
            }
            _ => ctx.update(d, property, State::Ok, values),
        }
    }

    fn snoop(&mut self, _ctx: &mut Ctx, p: &Property) {
        let seen = &mut self.seen;
        let position = || Some((p.number_value("RA")? * 15.0, p.number_value("DEC")?));
        match p.name.as_str() {
            "EQUATORIAL_EOD_COORD" => {
                let new = position();
                // A slew to another field leaves the guide port's corrections behind.
                if let (Some((ra, dec)), Some((old_ra, old_dec))) = (new, seen.reported)
                    && quantum_sky::separation(ra, dec, old_ra, old_dec) > 0.1
                {
                    seen.offset = (0.0, 0.0);
                }
                seen.reported = new;
            }
            "SIM_TRUE_COORD" => seen.true_position = position(),
            "ABS_FOCUS_POSITION" => seen.focus = p.number_value("FOCUS_ABSOLUTE_POSITION"),
            "FILTER_SLOT" => seen.slot = p.number_value("FILTER_SLOT_VALUE").map(|v| v as usize),
            "FILTER_NAME" => {
                seen.filter_names = (1..)
                    .map_while(|i| p.text_value(&format!("FILTER_SLOT_NAME_{i}")).map(str::to_string))
                    .collect();
            }
            "ABS_ROTATOR_ANGLE" => seen.rotation = p.number_value("ANGLE").unwrap_or(0.0),
            "FLAT_LIGHT_CONTROL" => seen.panel_on = p.is_on("FLAT_LIGHT_ON"),
            "FLAT_LIGHT_INTENSITY" => seen.panel_level = p.number_value("FLAT_LIGHT_INTENSITY_VALUE").unwrap_or(0.0),
            "SIM_GUIDE_OFFSET" => {
                seen.offset = (p.number_value("EAST").unwrap_or(0.0), p.number_value("NORTH").unwrap_or(0.0));
            }
            _ => {}
        }
    }

    fn snoop_gone(&mut self, _ctx: &mut Ctx, _device: &str, property: &str) {
        let seen = &mut self.seen;
        match property {
            "EQUATORIAL_EOD_COORD" => seen.reported = None,
            "SIM_TRUE_COORD" => seen.true_position = None,
            "ABS_FOCUS_POSITION" => seen.focus = None,
            "FILTER_SLOT" => seen.slot = None,
            "FILTER_NAME" => seen.filter_names.clear(),
            "ABS_ROTATOR_ANGLE" => seen.rotation = 0.0,
            "FLAT_LIGHT_CONTROL" => seen.panel_on = false,
            "SIM_GUIDE_OFFSET" => seen.offset = (0.0, 0.0),
            _ => {}
        }
    }

    fn tick(&mut self, ctx: &mut Ctx, dt: f64) {
        let d = self.profile.device;
        self.tick_cooling(ctx, dt);
        for (left, offset, name, elements) in [
            (&mut self.guiding.0, &mut self.seen.offset.0, "TELESCOPE_TIMED_GUIDE_WE", ["TIMED_GUIDE_W", "TIMED_GUIDE_E"]),
            (&mut self.guiding.1, &mut self.seen.offset.1, "TELESCOPE_TIMED_GUIDE_NS", ["TIMED_GUIDE_N", "TIMED_GUIDE_S"]),
        ] {
            if *left == 0.0 {
                continue;
            }
            let used = left.abs().min(dt) * left.signum();
            *offset += used * GUIDE_RATE;
            *left -= used;
            if left.abs() < 1e-6 {
                *left = 0.0;
                ctx.set_numbers(d, name, State::Idle, &[(elements[0], 0.0), (elements[1], 0.0)]);
                self.publish_offset_needed = true;
            }
        }
        if std::mem::take(&mut self.publish_offset_needed) {
            self.publish_offset(ctx);
        }
        let Some(pending) = &mut self.pending else { return };
        let before = pending.left.ceil();
        pending.left -= dt;
        if pending.left <= 0.0 {
            let pending = self.pending.take().expect("present");
            self.expose(ctx, pending);
        } else if pending.left.ceil() != before {
            let left = pending.left;
            ctx.set_numbers(d, "CCD_EXPOSURE", State::Busy, &[("CCD_EXPOSURE_VALUE", left)]);
        }
    }
}
