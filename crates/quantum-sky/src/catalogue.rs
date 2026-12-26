//! Star catalogue file: a header, an index of cells, then 11 bytes per star.
//!
//! `QSTARS02`, then one `u32` first-star number per cell plus one for the end, then the stars in
//! cell order: right ascension `u32` (full circle = 2^32), declination `i32` (1e-7 degree),
//! magnitude `i16` (millimagnitudes), colour B−V `i8` (0.05 steps). All little-endian, ICRS,
//! epoch J2000.

use crate::{Star, StarCatalogue, separation, tiles};
use std::io::{self, Write};
use std::path::Path;

const MAGIC: &[u8; 8] = b"QSTARS02";
const RECORD: usize = 11;
const BV_STEP: f64 = 0.05;

pub struct FileCatalogue {
    data: Vec<u8>,
    /// Number of the first cell of each band.
    band_start: Vec<usize>,
    stars_at: usize,
}

fn band_starts() -> Vec<usize> {
    let mut starts = vec![0];
    for band in 0..tiles::BANDS {
        starts.push(starts[band] + tiles::cells(band));
    }
    starts
}

impl FileCatalogue {
    pub fn open(path: &Path) -> io::Result<Self> {
        Self::from_bytes(std::fs::read(path)?)
    }

    pub fn from_bytes(data: Vec<u8>) -> io::Result<Self> {
        let bad = || io::Error::new(io::ErrorKind::InvalidData, "not a Quantum star catalogue of this version; rebuild it");
        let band_start = band_starts();
        let stars_at = MAGIC.len() + (band_start[tiles::BANDS] + 1) * 4;
        if data.len() < stars_at || &data[..8] != MAGIC {
            return Err(bad());
        }
        let catalogue = FileCatalogue { data, band_start, stars_at };
        // The index must be ordered and end exactly at the end of the file.
        let total = band_starts()[tiles::BANDS];
        if (0..total).any(|i| catalogue.first(i) > catalogue.first(i + 1))
            || catalogue.len() * RECORD != catalogue.data.len() - stars_at
        {
            return Err(bad());
        }
        Ok(catalogue)
    }

    pub fn len(&self) -> usize {
        self.first(self.band_start[tiles::BANDS])
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn first(&self, cell: usize) -> usize {
        let at = MAGIC.len() + cell * 4;
        u32::from_le_bytes(self.data[at..at + 4].try_into().expect("four bytes")) as usize
    }
}

impl StarCatalogue for FileCatalogue {
    fn cone(&self, ra: f64, dec: f64, radius: f64, faintest: f64) -> Vec<Star> {
        let mut stars = Vec::new();
        tiles::covering(ra, dec, radius, |band, cell| {
            let index = self.band_start[band] + cell;
            let range = self.stars_at + self.first(index) * RECORD..self.stars_at + self.first(index + 1) * RECORD;
            for r in self.data[range].chunks_exact(RECORD) {
                let star = Star {
                    ra: f64::from(u32::from_le_bytes(r[0..4].try_into().expect("four"))) / 4_294_967_296.0 * 360.0,
                    dec: f64::from(i32::from_le_bytes(r[4..8].try_into().expect("four"))) / 1e7,
                    magnitude: f64::from(i16::from_le_bytes(r[8..10].try_into().expect("two"))) / 1000.0,
                    bv: f64::from(r[10] as i8) * BV_STEP,
                };
                if star.magnitude <= faintest && separation(ra, dec, star.ra, star.dec) <= radius {
                    stars.push(star);
                }
            }
        });
        stars
    }
}

pub fn write(out: &mut impl Write, stars: &[Star]) -> io::Result<()> {
    let starts = band_starts();
    let mut keyed: Vec<(usize, &Star)> = stars
        .iter()
        .map(|s| {
            let (band, cell) = tiles::locate(s.ra, s.dec);
            (starts[band] + cell, s)
        })
        .collect();
    keyed.sort_by_key(|(cell, _)| *cell);
    out.write_all(MAGIC)?;
    let mut next = 0;
    for cell in 0..=starts[tiles::BANDS] {
        while next < keyed.len() && keyed[next].0 < cell {
            next += 1;
        }
        out.write_all(&(next as u32).to_le_bytes())?;
    }
    for (_, s) in keyed {
        out.write_all(&((s.ra.rem_euclid(360.0) / 360.0 * 4_294_967_296.0) as u32).to_le_bytes())?;
        out.write_all(&((s.dec * 1e7).round() as i32).to_le_bytes())?;
        out.write_all(&((s.magnitude * 1000.0).round() as i16).to_le_bytes())?;
        out.write_all(&((s.bv / BV_STEP).round().clamp(-128.0, 127.0) as i8).to_le_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_reads_across_zero_and_at_the_pole() {
        let star = |ra, dec| Star { ra, dec, magnitude: 8.5, bv: -0.2 };
        let mut bytes = Vec::new();
        write(&mut bytes, &[star(359.9, 10.0), star(0.1, 10.0), star(180.0, 89.9), star(100.0, -45.0)]).unwrap();
        let catalogue = FileCatalogue::from_bytes(bytes.clone()).unwrap();
        assert_eq!(catalogue.len(), 4);
        assert!((catalogue.cone(100.0, -45.0, 0.1, 14.0)[0].bv + 0.2).abs() < 1e-9);
        assert_eq!(catalogue.cone(0.0, 10.0, 0.5, 14.0).len(), 2);
        assert_eq!(catalogue.cone(0.0, 89.8, 0.5, 14.0).len(), 1);
        assert!(catalogue.cone(0.0, 10.0, 0.5, 8.0).is_empty());
        bytes.pop();
        assert!(FileCatalogue::from_bytes(bytes).is_err());
    }
}
