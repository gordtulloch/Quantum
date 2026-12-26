//! Downloads a magnitude-limited subset of Gaia DR3 from ESA's archive for the camera
//! simulators (SIM-270, SIM-280). Never run automatically, and nothing it fetches is shipped.

use quantum_sky::{SOLAR_BV, Star};
use std::error::Error;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig};

const SERVICE: &str = "https://gea.esac.esa.int/tap-server/tap/sync";
/// The archive returns at most this many rows to an anonymous user.
const ROW_LIMIT: usize = 50_000;
/// Gaia positions are for this epoch.
const EPOCH: f64 = 2016.0;
const USAGE: &str = "usage: quantum-gaia [--limit <G magnitude>] [--region <ra> <dec> <radius degrees>] [--out <file>]
Without --region the whole sky is downloaded, to magnitude 13 unless --limit says otherwise.
With --region only that circle is fetched, to magnitude 15.";

const TERMS: &str = "
Gaia data are distributed by ESA under the Creative Commons licence CC BY-NC 3.0 IGO
(https://creativecommons.org/licenses/by-nc/3.0/igo/). NON-COMMERCIAL USE ONLY.
For commercial use see https://www.cosmos.esa.int/web/esdc/terms-and-conditions

Credit: ESA/Gaia/DPAC. This work has made use of data from the European Space Agency (ESA)
mission Gaia (https://www.cosmos.esa.int/gaia), processed by the Gaia Data Processing and
Analysis Consortium (DPAC, https://www.cosmos.esa.int/web/gaia/dpac/consortium).
";

struct Options {
    limit: f64,
    region: Option<(f64, f64, f64)>,
    out: PathBuf,
}

fn options() -> Result<Options, Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let (mut limit, mut region, mut out) = (None, None, None);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(USAGE);
        match arg.as_str() {
            "--limit" => limit = Some(value()?.parse()?),
            "--region" => region = Some((value()?.parse()?, value()?.parse()?, value()?.parse()?)),
            "--out" => out = Some(PathBuf::from(value()?)),
            _ => return Err(USAGE.into()),
        }
    }
    // Narrow fields need faint stars; the whole sky that deep would be very large.
    let limit = limit.unwrap_or(if region.is_some() { 15.0 } else { 13.0 });
    if !(6.0..=16.0).contains(&limit) {
        return Err("the limit must be between magnitude 6 and 16".into());
    }
    let out = match out {
        Some(out) => out,
        None => quantum_platform::config_dir().ok_or("no configuration folder; give --out")?.join("gaia.qstars"),
    };
    Ok(Options { limit, region, out })
}

fn query(condition: &str, limit: f64) -> String {
    format!(
        "SELECT ra,dec,pmra,pmdec,phot_g_mean_mag,bp_rp FROM gaiadr3.gaia_source \
         WHERE {condition} AND phot_g_mean_mag<={limit}"
    )
}

/// One request, repeated while the archive is busy.
fn fetch(agent: &ureq::Agent, adql: &str) -> Result<String, Box<dyn Error>> {
    let mut wait = 5;
    loop {
        let result = agent
            .post(SERVICE)
            .send_form([("REQUEST", "doQuery"), ("LANG", "ADQL"), ("FORMAT", "csv"), ("QUERY", adql)])
            .and_then(|mut r| r.body_mut().with_config().limit(64 * 1024 * 1024).read_to_string());
        match result {
            Ok(text) if text.starts_with("ra,dec,") => return Ok(text),
            Ok(_) if wait > 160 => return Err("the archive did not return a table".into()),
            Err(e) if wait > 160 => return Err(e.into()),
            Ok(_) => eprintln!("  unexpected reply; trying again in {wait} s"),
            Err(e) => eprintln!("  {e}; trying again in {wait} s"),
        }
        std::thread::sleep(Duration::from_secs(wait));
        wait *= 2;
    }
}

/// One row, moved back to epoch J2000.
fn parse(line: &str) -> Option<Star> {
    let mut fields = line.split(',').map(|f| f.trim().parse::<f64>().ok());
    let mut next = || fields.next().flatten();
    let (ra, dec, pmra, pmdec, g, bp_rp) = (next(), next(), next(), next(), next(), next());
    let (ra, dec) = (ra?, dec?);
    let years = EPOCH - 2000.0;
    let dec_2000 = dec - pmdec.unwrap_or(0.0) * years / 3.6e6;
    let ra_2000 = ra - pmra.unwrap_or(0.0) * years / 3.6e6 / dec.to_radians().cos();
    // An approximate conversion of the Gaia colour to B−V.
    Some(Star { ra: ra_2000.rem_euclid(360.0), dec: dec_2000, magnitude: g?, bv: bp_rp.map_or(SOLAR_BV, |c| 0.8 * c) })
}

/// A HEALPix tile: its stars are one range of Gaia source identifiers.
fn tile_condition(level: u32, index: u64) -> String {
    let size = (1u64 << 35) << (2 * (12 - level));
    format!("source_id BETWEEN {} AND {}", index * size, (index + 1) * size - 1)
}

/// Fetch a tile, splitting it if it holds more than one reply can carry. Finished tiles are
/// kept, so an interrupted download carries on where it stopped.
fn tile(agent: &ureq::Agent, work: &Path, level: u32, index: u64, limit: f64, stars: &mut Vec<Star>) -> Result<(), Box<dyn Error>> {
    let file = work.join(format!("tile-{level}-{index}.csv"));
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(_) => {
            let text = fetch(agent, &query(&tile_condition(level, index), limit))?;
            let temporary = file.with_extension("tmp");
            std::fs::write(&temporary, &text)?;
            std::fs::rename(&temporary, &file)?;
            text
        }
    };
    if text.lines().count() > ROW_LIMIT {
        if level >= 7 {
            return Err("too many stars in one tile; use a brighter limit".into());
        }
        for child in 0..4 {
            tile(agent, work, level + 1, index * 4 + child, limit, stars)?;
        }
    } else {
        stars.extend(text.lines().skip(1).filter_map(parse));
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let options = options()?;
    println!("{TERMS}");
    print!("Type yes to confirm that your use is non-commercial: ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    if answer.trim() != "yes" {
        return Err("not confirmed; nothing was downloaded".into());
    }

    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(180)))
        .build()
        .into();
    let folder = options.out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder)?;
    let mut stars = Vec::new();

    if let Some((ra, dec, radius)) = options.region {
        let cone = format!("1=CONTAINS(POINT('ICRS',ra,dec),CIRCLE('ICRS',{ra},{dec},{radius}))");
        let text = fetch(&agent, &query(&cone, options.limit))?;
        if text.lines().count() > ROW_LIMIT {
            return Err("that region holds too many stars; use a smaller radius or a brighter limit".into());
        }
        stars.extend(text.lines().skip(1).filter_map(parse));
    } else {
        let work = folder.join(format!("gaia-tiles-g{}", options.limit));
        std::fs::create_dir_all(&work)?;
        println!("Downloading the whole sky. It can be stopped and started again.");
        for index in 0..192 {
            tile(&agent, &work, 2, index, options.limit, &mut stars)?;
            println!("  tile {} of 192, {} stars", index + 1, stars.len());
        }
        println!("The downloaded tables in {} can be deleted afterwards.", work.display());
    }

    let temporary = options.out.with_extension("tmp");
    let mut out = BufWriter::new(std::fs::File::create(&temporary)?);
    quantum_sky::catalogue::write(&mut out, &stars)?;
    out.flush()?;
    drop(out);
    std::fs::rename(&temporary, &options.out)?;
    println!("{} stars written to {}", stars.len(), options.out.display());
    println!("Choose Gaia with the camera's SIM_CATALOGUE property. Credit: ESA/Gaia/DPAC.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_cover_the_sky_and_rows_return_to_2000() {
        assert_eq!(tile_condition(2, 0), "source_id BETWEEN 0 AND 36028797018963967");
        assert!(tile_condition(2, 191).ends_with("6917529027641081855"));
        let star = parse("10.0,0.0,3600000.0,0.0,12.5,").unwrap();
        assert!((star.ra - 354.0).abs() < 1e-9 && star.bv == SOLAR_BV);
        assert!(parse("10.0,0.0,,,,").is_none());
    }
}
