//! Renders test frames at positions spread evenly over the sky, for the plate-solving check.
//!
//! `frames <catalogue> <output directory> <count> <width> <height> <pixel um> <focal mm> <aperture mm> <seconds> [colour]`
//! Prints one line per frame: file, right ascension, declination (degrees, J2000).

use quantum_sky::catalogue::FileCatalogue;
use quantum_sky::fits::{Card, write_u16};
use quantum_sky::render::{Exposure, Frame, Optics, render};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() != 9 && a.len() != 10 {
        return Err("expected 9 or 10 arguments; see the head of frames.rs".into());
    }
    let bayer = a.get(9).filter(|v| *v == "colour").map(|_| [1.0; 3]);
    let sky = FileCatalogue::open(Path::new(&a[0]))?;
    let count: usize = a[2].parse()?;
    let (width, height): (usize, usize) = (a[3].parse()?, a[4].parse()?);
    let optics = Optics { pixel_um: a[5].parse()?, focal_length_mm: a[6].parse()?, aperture_mm: a[7].parse()? };
    let frame = Frame { x: 0, y: 0, width, height, binning: 1, sensor_width: width, sensor_height: height };
    for i in 0..count {
        // A golden-angle spiral: even coverage, and the same positions on every run.
        let ra = (i as f64 * 137.507_764) % 360.0;
        let dec = (1.0 - 2.0 * (i as f64 + 0.5) / count as f64).asin().to_degrees();
        let exposure = Exposure { ra, dec, seconds: a[8].parse()?, seed: i as u64 + 1, bayer, ..Default::default() };
        let image = render(&sky, &optics, &frame, &exposure);
        let file = Path::new(&a[1]).join(format!("frame{i:03}.fits"));
        std::fs::write(&file, write_u16(width, height, &image, &[Card::Number("FOCALLEN", optics.focal_length_mm)]))?;
        println!("{},{ra:.6},{dec:.6}", file.display());
    }
    Ok(())
}
