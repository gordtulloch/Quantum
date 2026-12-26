//! Gnomonic projection and star rendering.

use crate::{Random, SOLAR_BV, Star, StarCatalogue};

pub struct Optics {
    pub focal_length_mm: f64,
    pub aperture_mm: f64,
    pub pixel_um: f64,
}

pub struct Frame {
    /// Subframe origin and size in binned pixels.
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
    pub binning: usize,
    /// Full sensor size in unbinned pixels.
    pub sensor_width: usize,
    pub sensor_height: usize,
}

pub struct Exposure {
    /// Pointing, degrees.
    pub ra: f64,
    pub dec: f64,
    /// Camera angle, degrees; turns the field about its centre.
    pub rotation: f64,
    pub seconds: f64,
    /// Star width in arc seconds.
    pub fwhm_arcsec: f64,
    /// The shutter is open: `false` renders a dark or bias frame.
    pub light: bool,
    /// Fraction of light the filter passes (monochrome sensor).
    pub throughput: f64,
    /// `Some` for a colour sensor with an RGGB filter array: the fraction of light the red,
    /// green and blue pixels receive through the filter in use. `throughput` is then ignored.
    pub bayer: Option<[f64; 3]>,
    /// Counts per second per pixel from a light panel over the aperture; it hides the sky.
    pub panel_rate: f64,
    /// Dark current, counts per second per pixel.
    pub dark_rate: f64,
    /// Amplification; 1 is the default gain.
    pub gain: f64,
    /// Bias level in counts.
    pub bias: f64,
    pub seed: u64,
}

impl Default for Exposure {
    fn default() -> Self {
        Exposure {
            ra: 0.0, dec: 0.0, rotation: 0.0, seconds: 1.0, fwhm_arcsec: 2.8, light: true,
            throughput: 1.0, bayer: None, panel_rate: 0.0, dark_rate: 0.0, gain: 1.0, bias: 1000.0, seed: 1,
        }
    }
}

const READ_NOISE: f64 = 8.0;
const SKY_PER_S: f64 = 20.0;
const FAINTEST: f64 = 16.0;
/// Counts per second from a magnitude 0 star through a 100 mm aperture.
const ZERO_POINT: f64 = 2.0e8;
const BETA: f64 = 2.5;
/// Light lost in the extreme corners.
const VIGNETTING: f64 = 0.25;
/// Relative sensitivity of red, green and blue pixels, roughly that of a Sony colour sensor.
const COLOUR_RESPONSE: [f64; 3] = [0.6, 1.0, 0.7];

/// Colour (0 red, 1 green, 2 blue) of an unbinned sensor pixel in an RGGB array.
fn channel(x: usize, y: usize) -> usize {
    (x & 1) + (y & 1)
}

/// How a star's light divides between the colours, relative to the Sun's.
fn colour(bv: f64) -> [f64; 3] {
    let excess = bv - SOLAR_BV;
    [10f64.powf(0.2 * excess), 1.0, 10f64.powf(-0.28 * excess)]
}

/// Unbinned pixel position of a star, or `None` if it is behind the projection plane.
pub fn project(star: &Star, ra: f64, dec: f64, scale_px_per_rad: f64, width: f64, height: f64) -> Option<(f64, f64)> {
    let (d0, d, dr) = (dec.to_radians(), star.dec.to_radians(), (star.ra - ra).to_radians());
    let c = d0.sin() * d.sin() + d0.cos() * d.cos() * dr.cos();
    if c <= 0.1 {
        return None;
    }
    let xi = d.cos() * dr.sin() / c;
    let eta = (d0.cos() * d.sin() - d0.sin() * d.cos() * dr.cos()) / c;
    // North up, east to the left.
    Some((width / 2.0 - xi * scale_px_per_rad, height / 2.0 - eta * scale_px_per_rad))
}

pub fn render(sky: &dyn StarCatalogue, optics: &Optics, frame: &Frame, e: &Exposure) -> Vec<u16> {
    let (w, h, bin) = (frame.width, frame.height, frame.binning.max(1) as f64);
    let (sw, sh) = (frame.sensor_width as f64, frame.sensor_height as f64);
    let scale = optics.focal_length_mm / (optics.pixel_um / 1000.0);
    let mut random = Random::new(e.seed);
    let panel = if e.light { e.panel_rate } else { 0.0 };
    let glow = if !e.light { 0.0 } else if panel > 0.0 { panel } else { SKY_PER_S };
    // A colour array only means something while pixels are not binned together.
    let bayer = e.bayer.filter(|_| frame.binning <= 1);
    let response = match bayer {
        Some(filter) => [0, 1, 2].map(|c| filter[c] * COLOUR_RESPONSE[c]),
        None => [e.throughput; 3],
    };
    let at = |x: usize, y: usize| if bayer.is_some() { channel(frame.x + x, frame.y + y) } else { 0 };
    // Light reaching each pixel before vignetting.
    let mut image: Vec<f64> =
        (0..w * h).map(|i| glow * response[at(i % w, i / w)] * e.seconds * bin * bin).collect();

    if e.light && panel <= 0.0 {
        let radius = (sw.hypot(sh) / 2.0 / scale).atan().to_degrees() * 1.05;
        let fwhm = (e.fwhm_arcsec / 206_265.0 * scale / bin).max(1.2);
        let alpha = fwhm / (2.0 * (2f64.powf(1.0 / BETA) - 1.0).sqrt());
        let area = (optics.aperture_mm / 100.0).powi(2);
        let (sin, cos) = e.rotation.to_radians().sin_cos();
        for star in sky.cone(e.ra, e.dec, radius, FAINTEST) {
            let Some((px, py)) = project(&star, e.ra, e.dec, scale, sw, sh) else { continue };
            let (dx, dy) = (px - sw / 2.0, py - sh / 2.0);
            let (sx, sy) = (sw / 2.0 + dx * cos - dy * sin, sh / 2.0 + dx * sin + dy * cos);
            let (cx, cy) = (sx / bin - frame.x as f64, sy / bin - frame.y as f64);
            let flux = ZERO_POINT * area * e.seconds * 10f64.powf(-0.4 * star.magnitude);
            let tint = if bayer.is_some() { colour(star.bv) } else { [1.0; 3] };
            let share = [0, 1, 2].map(|c| response[c] * tint[c]);
            // Moffat profile, normalised to the star's total flux.
            let peak = flux * (BETA - 1.0) / (std::f64::consts::PI * alpha * alpha);
            let reach = (fwhm * if fwhm < 10.0 { 4.0 } else { 2.5 }).ceil() as i64;
            let (ix, iy) = (cx.floor() as i64, cy.floor() as i64);
            if ix + reach < 0 || iy + reach < 0 || ix - reach >= w as i64 || iy - reach >= h as i64 {
                continue;
            }
            for y in (iy - reach).max(0)..=(iy + reach).min(h as i64 - 1) {
                for x in (ix - reach).max(0)..=(ix + reach).min(w as i64 - 1) {
                    let r2 = (x as f64 + 0.5 - cx).powi(2) + (y as f64 + 0.5 - cy).powi(2);
                    let (x, y) = (x as usize, y as usize);
                    image[y * w + x] += share[at(x, y)] * peak * (1.0 + r2 / (alpha * alpha)).powf(-BETA);
                }
            }
        }
    }

    let dark = e.dark_rate * e.seconds * bin * bin;
    let corner = (sw * sw + sh * sh) / 4.0;
    image
        .iter()
        .enumerate()
        .map(|(i, light)| {
            let x = (frame.x as f64 + (i % w) as f64 + 0.5) * bin - sw / 2.0;
            let y = (frame.y as f64 + (i / w) as f64 + 0.5) * bin - sh / 2.0;
            let signal = (light * (1.0 - VIGNETTING * (x * x + y * y) / corner) + dark) * e.gain;
            // Shot noise on the signal plus read noise.
            let noise = (READ_NOISE * READ_NOISE + signal.max(0.0)).sqrt() * e.gain.sqrt();
            (e.bias + signal + random.gaussian() * noise).round().clamp(0.0, 65535.0) as u16
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SyntheticSky;

    #[test]
    fn projects_centre_and_east() {
        let centre = Star { ra: 10.0, dec: 20.0, magnitude: 1.0, bv: 0.0 };
        assert_eq!(project(&centre, 10.0, 20.0, 1000.0, 100.0, 80.0), Some((50.0, 40.0)));
        let east = Star { ra: 10.5, ..centre };
        assert!(project(&east, 10.0, 20.0, 1000.0, 100.0, 80.0).unwrap().0 < 50.0);
    }

    #[test]
    fn light_has_stars_and_dark_does_not() {
        let optics = Optics { focal_length_mm: 500.0, aperture_mm: 100.0, pixel_um: 5.2 };
        let frame = Frame { x: 0, y: 0, width: 640, height: 480, binning: 1, sensor_width: 640, sensor_height: 480 };
        let mut e = Exposure { ra: 80.0, dec: 10.0, seconds: 2.0, fwhm_arcsec: 3.0, ..Default::default() };
        let light = render(&SyntheticSky, &optics, &frame, &e);
        e.light = false;
        let dark = render(&SyntheticSky, &optics, &frame, &e);
        assert!(*light.iter().max().unwrap() > 5000);
        assert!(*dark.iter().max().unwrap() < 1100);
    }

    #[test]
    fn colour_sensor_shows_the_array_and_binning_hides_it() {
        let optics = Optics { focal_length_mm: 500.0, aperture_mm: 100.0, pixel_um: 5.2 };
        let mut frame = Frame { x: 0, y: 0, width: 200, height: 200, binning: 1, sensor_width: 200, sensor_height: 200 };
        let e = Exposure { panel_rate: 20_000.0, bayer: Some([1.0; 3]), ..Default::default() };
        let flat = render(&SyntheticSky, &optics, &frame, &e);
        let at = |x: usize, y: usize| f64::from(flat[y * 200 + x]);
        assert!(at(100, 100) < at(101, 100) * 0.8, "red below green");
        assert!(at(101, 101) < at(101, 100) * 0.85, "blue below green");
        frame.binning = 2;
        (frame.width, frame.height) = (100, 100);
        let binned = render(&SyntheticSky, &optics, &frame, &e);
        assert!((f64::from(binned[50 * 100 + 50]) / f64::from(binned[50 * 100 + 51]) - 1.0).abs() < 0.05);
    }

    #[test]
    fn panel_gives_a_vignetted_flat() {
        let optics = Optics { focal_length_mm: 500.0, aperture_mm: 100.0, pixel_um: 5.2 };
        let frame = Frame { x: 0, y: 0, width: 200, height: 200, binning: 1, sensor_width: 200, sensor_height: 200 };
        let e = Exposure { panel_rate: 20_000.0, ..Default::default() };
        let flat = render(&SyntheticSky, &optics, &frame, &e);
        let (centre, corner) = (f64::from(flat[100 * 200 + 100]), f64::from(flat[0]));
        assert!((19_000.0..23_000.0).contains(&centre), "{centre}");
        assert!(corner < centre * 0.85, "{corner} {centre}");
    }
}
