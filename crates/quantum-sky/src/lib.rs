//! Star data, projection, rendering and FITS output (SDD 5.3).
//!
//! Stars come from a catalogue file made from Tycho-2 ([`catalogue::FileCatalogue`]).
//! [`SyntheticSky`], an invented star field, serves tests and stands in when the file is
//! missing; its stars cannot be plate solved.

pub mod catalogue;
pub mod epoch;
pub mod fits;
pub mod render;
mod tiles;

#[derive(Debug, Clone, Copy)]
pub struct Star {
    /// Degrees.
    pub ra: f64,
    pub dec: f64,
    pub magnitude: f64,
    /// Colour index B−V; see [`SOLAR_BV`].
    pub bv: f64,
}

/// The Sun's colour, used where a star's is unknown.
pub const SOLAR_BV: f64 = 0.65;

pub trait StarCatalogue: Send {
    /// Stars within `radius` degrees of the centre, no fainter than `faintest`.
    fn cone(&self, ra: f64, dec: f64, radius: f64, faintest: f64) -> Vec<Star>;
}

/// Angular separation in degrees.
pub fn separation(ra1: f64, dec1: f64, ra2: f64, dec2: f64) -> f64 {
    let (d1, d2, dr) = (dec1.to_radians(), dec2.to_radians(), (ra2 - ra1).to_radians());
    let c = d1.sin() * d2.sin() + d1.cos() * d2.cos() * dr.cos();
    c.clamp(-1.0, 1.0).acos().to_degrees()
}

/// Small deterministic generator (SplitMix64).
pub(crate) struct Random(u64);

impl Random {
    pub(crate) fn new(seed: u64) -> Self {
        Random(seed)
    }

    pub(crate) fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    pub(crate) fn gaussian(&mut self) -> f64 {
        let (u, v) = (self.next().max(1e-12), self.next());
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
    }
}

/// About 150 stars per square degree to magnitude 14, fixed on the sky.
pub struct SyntheticSky;

const DENSITY: f64 = 150.0;

impl StarCatalogue for SyntheticSky {
    fn cone(&self, ra: f64, dec: f64, radius: f64, faintest: f64) -> Vec<Star> {
        let mut stars = Vec::new();
        tiles::covering(ra, dec, radius, |band, index| {
            let low = band as f64 - 90.0;
            let cell = 360.0 / tiles::cells(band) as f64;
            let per_cell = (DENSITY * cell * (low + 0.5).to_radians().cos().max(0.01)).round() as usize;
            let mut random = Random::new(((band as u64) << 32) | index as u64);
            for _ in 0..per_cell {
                let star = Star {
                    ra: (index as f64 + random.next()) * cell,
                    dec: low + random.next(),
                    // Counts grow about threefold per magnitude.
                    magnitude: 14.0 + random.next().max(1e-9).log10() / 0.48,
                    bv: -0.1 + 1.6 * ((index * 31 + band) % 17) as f64 / 17.0,
                };
                if star.magnitude <= faintest && separation(ra, dec, star.ra, star.dec) <= radius {
                    stars.push(star);
                }
            }
        });
        stars
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_sky_is_repeatable_and_wraps_at_zero() {
        let a = SyntheticSky.cone(0.0, 20.0, 0.5, 14.0);
        let b = SyntheticSky.cone(360.0, 20.0, 0.5, 14.0);
        assert_eq!(a.len(), b.len());
        assert!(a.iter().any(|s| s.ra > 359.0) && a.iter().any(|s| s.ra < 1.0));
        // About 0.79 square degrees.
        assert!((60..200).contains(&a.len()), "{}", a.len());
        assert!(!SyntheticSky.cone(100.0, 89.9, 0.5, 14.0).is_empty());
    }
}
