//! Precession between the equinox of date (what a mount reports) and J2000 (the catalogue).

/// Julian centuries since J2000.
pub fn centuries(unix_seconds: f64) -> f64 {
    (unix_seconds / 86_400.0 + 2_440_587.5 - 2_451_545.0) / 36_525.0
}

/// Position of date, `t` centuries after J2000, expressed in J2000. Degrees.
/// IAU 1976 precession (Meeus, chapter 21); nutation and aberration are ignored.
pub fn to_j2000(ra: f64, dec: f64, t: f64) -> (f64, f64) {
    let arcsec = |v: f64| (v / 3600.0).to_radians();
    let zeta = arcsec(2306.2181 * t + 0.30188 * t * t + 0.017998 * t * t * t);
    let z = arcsec(2306.2181 * t + 1.09468 * t * t + 0.018203 * t * t * t);
    let theta = arcsec(2004.3109 * t - 0.42665 * t * t - 0.041833 * t * t * t);
    // The inverse rotation swaps zeta and z and reverses the signs.
    let (d, a) = (dec.to_radians(), ra.to_radians() - z);
    let x = d.cos() * a.sin();
    let y = theta.cos() * d.cos() * a.cos() + theta.sin() * d.sin();
    let w = -theta.sin() * d.cos() * a.cos() + theta.cos() * d.sin();
    ((x.atan2(y) - zeta).to_degrees().rem_euclid(360.0), w.clamp(-1.0, 1.0).asin().to_degrees())
}

/// Azimuth of a position of date, degrees east of north, from a site at a given time.
pub fn azimuth(ra: f64, dec: f64, latitude: f64, longitude_east: f64, unix_seconds: f64) -> f64 {
    let days = unix_seconds / 86_400.0 + 2_440_587.5 - 2_451_545.0;
    let hour_angle = (280.460_618_37 + 360.985_647_366_29 * days + longitude_east - ra).to_radians();
    let (d, l) = (dec.to_radians(), latitude.to_radians());
    let east = -d.cos() * hour_angle.sin();
    let north = l.cos() * d.sin() - l.sin() * d.cos() * hour_angle.cos();
    east.atan2(north).to_degrees().rem_euclid(360.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn azimuth_of_a_star_on_the_meridian() {
        // At J2000.0 the sidereal time at Greenwich is 280.46 degrees.
        let south = azimuth(280.460_618, 0.0, 51.5, 0.0, 946_728_000.0);
        assert!((south - 180.0).abs() < 0.01, "{south}");
        let west = azimuth(280.460_618 - 60.0, 0.0, 51.5, 0.0, 946_728_000.0);
        assert!(west > 180.0 && west < 360.0, "{west}");
    }

    #[test]
    fn matches_the_worked_example() {
        // Meeus example 21.b: theta Persei, proper motion applied, to 2028 November 13.19.
        let t = (2_462_088.69 - 2_451_545.0) / 36_525.0;
        let (ra, dec) = to_j2000(41.547214, 49.348483, t);
        assert!((ra - 41.054063).abs() < 1e-4, "{ra}");
        assert!((dec - 49.227750).abs() < 1e-4, "{dec}");
    }
}
