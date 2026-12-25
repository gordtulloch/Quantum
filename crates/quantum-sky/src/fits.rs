//! The subset of FITS that Quantum writes: one 16-bit unsigned image (ADR-005).

use std::time::{SystemTime, UNIX_EPOCH};

pub enum Card<'a> {
    Number(&'a str, f64),
    Integer(&'a str, i64),
    Text(&'a str, &'a str),
}

fn card(key: &str, value: String) -> String {
    format!("{:<80.80}", format!("{key:<8}= {value}"))
}

pub fn write_u16(width: usize, height: usize, data: &[u16], cards: &[Card]) -> Vec<u8> {
    assert_eq!(data.len(), width * height);
    let mut header = vec![
        card("SIMPLE", format!("{:>20}", "T")),
        card("BITPIX", format!("{:>20}", 16)),
        card("NAXIS", format!("{:>20}", 2)),
        card("NAXIS1", format!("{width:>20}")),
        card("NAXIS2", format!("{height:>20}")),
        card("BZERO", format!("{:>20}", 32768)),
        card("BSCALE", format!("{:>20}", 1)),
    ];
    header.extend(cards.iter().map(|c| match c {
        Card::Number(k, v) => card(k, format!("{:>20}", format!("{v:?}"))),
        Card::Integer(k, v) => card(k, format!("{v:>20}")),
        Card::Text(k, v) => card(k, format!("'{:<8}'", v.replace('\'', "''"))),
    }));
    header.push(format!("{:<80}", "END"));

    let mut out = header.concat().into_bytes();
    out.resize(out.len().next_multiple_of(2880), b' ');
    out.reserve(data.len() * 2 + 2880);
    for &v in data {
        out.extend_from_slice(&((v as i32 - 32768) as i16).to_be_bytes());
    }
    out.resize(out.len().next_multiple_of(2880), 0);
    out
}

/// `YYYY-MM-DDThh:mm:ss.sss` in UTC.
pub fn timestamp(t: SystemTime) -> String {
    let since = t.duration_since(UNIX_EPOCH).unwrap_or_default();
    let (secs, ms) = (since.as_secs() as i64, since.subsec_millis());
    let (days, rest) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{ms:03}", rest / 3600, rest / 60 % 60, rest % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn blocks_and_offset() {
        let f = write_u16(2, 1, &[0, 65535], &[Card::Text("FRAME", "Light")]);
        assert_eq!(f.len(), 5760);
        assert_eq!(&f[2880..2884], &[0x80, 0x00, 0x7f, 0xff]);
    }

    #[test]
    fn dates() {
        assert_eq!(timestamp(UNIX_EPOCH), "1970-01-01T00:00:00.000");
        assert_eq!(timestamp(UNIX_EPOCH + Duration::from_secs(951_782_400)), "2000-02-29T00:00:00.000");
    }
}
