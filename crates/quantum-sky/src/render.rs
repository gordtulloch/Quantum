//! Gnomonic projection and star rendering.

use crate::{Random, Star, StarCatalogue};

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
    pub seconds: f64,
    /// Star width in arc seconds.
    pub fwhm_arcsec: f64,
    /// `false` renders a dark or bias frame.
    pub light: bool,
    pub seed: u64,
}

const BIAS: f64 = 1000.0;
const READ_NOISE: f64 = 8.0;
const SKY_PER_S: f64 = 20.0;
const FAINTEST: f64 = 14.0;
/// Counts per second from a magnitude 0 star through a 100 mm aperture.
const ZERO_POINT: f64 = 2.0e8;
const BETA: f64 = 2.5;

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
    let scale = optics.focal_length_mm / (optics.pixel_um / 1000.0);
    let mut random = Random::new(e.seed);
    let background = if e.light { SKY_PER_S * e.seconds * bin * bin } else { 0.0 };
    let mut image = vec![BIAS + background; w * h];

    if e.light {
        let (sw, sh) = (frame.sensor_width as f64, frame.sensor_height as f64);
        let radius = (sw.hypot(sh) / 2.0 / scale).atan().to_degrees() * 1.05;
        let fwhm = (e.fwhm_arcsec / 206_265.0 * scale / bin).max(1.2);
        let alpha = fwhm / (2.0 * (2f64.powf(1.0 / BETA) - 1.0).sqrt());
        let area = (optics.aperture_mm / 100.0).powi(2);
        for star in sky.cone(e.ra, e.dec, radius, FAINTEST) {
            let Some((sx, sy)) = project(&star, e.ra, e.dec, scale, sw, sh) else { continue };
            let (cx, cy) = (sx / bin - frame.x as f64, sy / bin - frame.y as f64);
            let flux = ZERO_POINT * area * e.seconds * 10f64.powf(-0.4 * star.magnitude);
            // Moffat profile, normalised to the star's total flux.
            let peak = flux * (BETA - 1.0) / (std::f64::consts::PI * alpha * alpha);
            let reach = (fwhm * 4.0).ceil() as i64;
            let (ix, iy) = (cx.floor() as i64, cy.floor() as i64);
            if ix + reach < 0 || iy + reach < 0 || ix - reach >= w as i64 || iy - reach >= h as i64 {
                continue;
            }
            for y in (iy - reach).max(0)..=(iy + reach).min(h as i64 - 1) {
                for x in (ix - reach).max(0)..=(ix + reach).min(w as i64 - 1) {
                    let r2 = (x as f64 + 0.5 - cx).powi(2) + (y as f64 + 0.5 - cy).powi(2);
                    image[y as usize * w + x as usize] += peak * (1.0 + r2 / (alpha * alpha)).powf(-BETA);
                }
            }
        }
    }

    image
        .into_iter()
        .map(|v| {
            // Shot noise on the signal plus read noise.
            let noise = (READ_NOISE * READ_NOISE + (v - BIAS).max(0.0)).sqrt();
            (v + random.gaussian() * noise).round().clamp(0.0, 65535.0) as u16
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SyntheticSky;

    #[test]
    fn projects_centre_and_east() {
        let centre = Star { ra: 10.0, dec: 20.0, magnitude: 1.0 };
        assert_eq!(project(&centre, 10.0, 20.0, 1000.0, 100.0, 80.0), Some((50.0, 40.0)));
        let east = Star { ra: 10.5, ..centre };
        assert!(project(&east, 10.0, 20.0, 1000.0, 100.0, 80.0).unwrap().0 < 50.0);
    }

    #[test]
    fn light_has_stars_and_dark_does_not() {
        let optics = Optics { focal_length_mm: 500.0, aperture_mm: 100.0, pixel_um: 5.2 };
        let frame = Frame { x: 0, y: 0, width: 640, height: 480, binning: 1, sensor_width: 640, sensor_height: 480 };
        let mut e = Exposure { ra: 80.0, dec: 10.0, seconds: 2.0, fwhm_arcsec: 3.0, light: true, seed: 1 };
        let light = render(&SyntheticSky, &optics, &frame, &e);
        e.light = false;
        let dark = render(&SyntheticSky, &optics, &frame, &e);
        assert!(*light.iter().max().unwrap() > 5000);
        assert!(*dark.iter().max().unwrap() < 1100);
    }
}
