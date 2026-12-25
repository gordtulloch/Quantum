//! Division of the sky into cells about one degree across.

pub const BANDS: usize = 180;

/// Cells in a band of declination; fewer towards the poles.
pub fn cells(band: usize) -> usize {
    let middle = (band as f64 - 89.5).to_radians();
    (360.0 * middle.cos().max(0.01)).ceil() as usize
}

/// Calls `visit(band, cell)` for every cell that may touch the cone.
pub fn covering(ra: f64, dec: f64, radius: f64, mut visit: impl FnMut(usize, usize)) {
    let first = ((dec - radius + 90.0).floor().max(0.0)) as usize;
    let last = ((dec + radius + 90.0).floor().min(BANDS as f64 - 1.0)) as usize;
    // Right ascension half-width of the cone, taken where the cone comes closest to a pole.
    let extreme = (dec.abs() + radius).min(90.0).to_radians().cos().max(1e-6);
    for band in first..=last {
        let count = cells(band);
        let size = 360.0 / count as f64;
        let reach = (radius / extreme + size).min(180.0);
        let start = ((ra - reach) / size).floor() as i64;
        let span = ((2.0 * reach / size).ceil() as i64 + 1).min(count as i64);
        for i in start..start + span {
            visit(band, i.rem_euclid(count as i64) as usize);
        }
    }
}

/// The cell holding a position.
pub fn locate(ra: f64, dec: f64) -> (usize, usize) {
    let band = ((dec + 90.0).floor().max(0.0) as usize).min(BANDS - 1);
    let count = cells(band);
    let cell = ((ra.rem_euclid(360.0) / 360.0 * count as f64) as usize).min(count - 1);
    (band, cell)
}
