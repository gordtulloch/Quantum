//! Build tool: converts the Tycho-2 distribution (CDS I/259) into a Quantum star catalogue.
//!
//! `quantum-stars <directory with tyc2.dat.NN.gz and suppl_1.dat.gz> <output file>`

use flate2::read::GzDecoder;
use quantum_sky::{SOLAR_BV, Star};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;

fn field(line: &str, from: usize, to: usize) -> Option<f64> {
    line.get(from..to)?.trim().parse().ok()
}

/// Johnson V from the Tycho magnitudes (ESA SP-1200, section 1.3).
/// Returns V and B−V.
fn visual(bt: Option<f64>, vt: Option<f64>) -> Option<(f64, f64)> {
    match (bt, vt) {
        (Some(bt), Some(vt)) => Some((vt - 0.090 * (bt - vt), 0.850 * (bt - vt))),
        (one, other) => Some((other.or(one)?, SOLAR_BV)),
    }
}

fn main_star(line: &str) -> Option<Star> {
    // Stars without a mean position have only the observed one.
    let ra = field(line, 15, 27).or_else(|| field(line, 152, 164))?;
    let dec = field(line, 28, 40).or_else(|| field(line, 165, 177))?;
    let (magnitude, bv) = visual(field(line, 110, 116), field(line, 123, 129))?;
    Some(Star { ra, dec, magnitude, bv })
}

fn supplement_star(line: &str) -> Option<Star> {
    // Positions are for J1991.25; bring them to J2000.
    let years = 2000.0 - 1991.25;
    let dec = field(line, 28, 40)? + field(line, 49, 56).unwrap_or(0.0) * years / 3.6e6;
    let ra = field(line, 15, 27)? + field(line, 41, 48).unwrap_or(0.0) * years / 3.6e6 / dec.to_radians().cos();
    let (magnitude, bv) = visual(field(line, 83, 89), field(line, 96, 102))?;
    Some(Star { ra, dec, magnitude, bv })
}

fn read(path: &Path, parse: fn(&str) -> Option<Star>, stars: &mut Vec<Star>) -> std::io::Result<usize> {
    let file = std::fs::File::open(path).map_err(|e| std::io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
    let mut skipped = 0;
    for line in BufReader::new(GzDecoder::new(file)).lines() {
        match parse(&line?) {
            Some(star) => stars.push(star),
            None => skipped += 1,
        }
    }
    Ok(skipped)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [input, output] = arguments.as_slice() else {
        return Err("usage: quantum-stars <Tycho-2 directory> <output file>".into());
    };
    let mut stars = Vec::new();
    let mut skipped = 0;
    for part in 0..20 {
        skipped += read(&Path::new(input).join(format!("tyc2.dat.{part:02}.gz")), main_star, &mut stars)?;
    }
    skipped += read(&Path::new(input).join("suppl_1.dat.gz"), supplement_star, &mut stars)?;
    let mut out = BufWriter::new(std::fs::File::create(output)?);
    quantum_sky::catalogue::write(&mut out, &stars)?;
    out.flush()?;
    println!("{} stars written, {skipped} skipped", stars.len());
    Ok(())
}
