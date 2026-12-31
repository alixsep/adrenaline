use std::fmt::Write;
use std::sync::LazyLock;

use regex::Regex;

use super::{Band, Curve, HIGHEST_FREQUENCY, LARGEST_GAIN, LOWEST_FREQUENCY, Shape, WIDTHS};

const SHELF_Q: f32 = 0.71;

static PREAMP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s*preamp:\s*(-?[\d.]+)\s*db").unwrap());
static FILTER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)^\s* filter\s*\d*: \s* on \s+ (?<shape>[a-z]+)
          (?: \s+ fc \s+ (?<frequency>[\d.]+) \s* hz )?
          (?: \s+ gain \s+ (?<gain>-?[\d.]+) \s* db )?
          (?: \s+ q \s+ (?<q>[\d.]+) )?",
    )
    .unwrap()
});

#[derive(Debug, PartialEq)]
pub struct Parsed {
    pub curve: Curve,
    pub ignored: usize,
}

pub fn parse(text: &str) -> Option<Parsed> {
    let filters: Vec<Option<Band>> = text
        .lines()
        .filter_map(|line| FILTER.captures(line))
        .map(|parts| {
            let shape = match parts["shape"].to_uppercase().as_str() {
                "PK" | "PEQ" => Shape::Bell,
                "LS" | "LSC" => Shape::LowShelf,
                "HS" | "HSC" => Shape::HighShelf,
                _ => return None,
            };
            let number = |name: &str| parts.name(name)?.as_str().parse::<f32>().ok();
            let q = match shape {
                Shape::Bell => number("q")?,
                _ => number("q").unwrap_or(SHELF_Q),
            };
            Some(Band {
                shape,
                frequency: number("frequency")?.clamp(LOWEST_FREQUENCY, HIGHEST_FREQUENCY),
                gain_db: number("gain")?.clamp(-LARGEST_GAIN, LARGEST_GAIN),
                q: q.clamp(*WIDTHS.start(), *WIDTHS.end()),
            })
        })
        .collect();
    let ignored = filters.iter().filter(|filter| filter.is_none()).count();
    let bands: Vec<Band> = filters.into_iter().flatten().collect();
    let preamp = text.lines().find_map(|line| PREAMP.captures(line));
    let curve = Curve {
        preamp_db: preamp.map_or(0.0, |parts| {
            parts[1].parse::<f32>().unwrap_or(0.0).min(LARGEST_GAIN)
        }),
        bands,
    };
    (!curve.bands.is_empty()).then_some(Parsed { curve, ignored })
}

pub fn write(curve: &Curve) -> String {
    let mut text = format!("Preamp: {:.1} dB\n", curve.preamp_db);
    for (index, band) in curve.bands.iter().enumerate() {
        let shape = match band.shape {
            Shape::Bell => "PK",
            Shape::LowShelf => "LSC",
            Shape::HighShelf => "HSC",
        };
        let _ = writeln!(
            text,
            "Filter {}: ON {shape} Fc {:.0} Hz Gain {:.1} dB Q {:.2}",
            index + 1,
            band.frequency,
            band.gain_db,
            band.q
        );
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_autoeq_files_and_its_own_exports() {
        let text = "Preamp: -6.4 dB\r\n\
                    Filter 1: ON LSC Fc 105 Hz Gain 6.5 dB Q 0.70\r\n\
                    Filter 2: ON PK Fc 2168 Hz Gain -3.0 dB Q 1.86\r\n\
                    Filter 3: OFF PK Fc 100 Hz Gain 3.0 dB Q 1.00\r\n\
                    Filter 4: ON HP Fc 30 Hz\r\n\
                    Filter 5: ON HSC Fc 10000 Hz Gain -2.5 dB Q 0.70\r\n";
        let parsed = parse(text).unwrap();
        assert_eq!(parsed.ignored, 1);
        assert_eq!(parsed.curve.preamp_db, -6.4);
        let shapes: Vec<Shape> = parsed.curve.bands.iter().map(|band| band.shape).collect();
        assert_eq!(shapes, [Shape::LowShelf, Shape::Bell, Shape::HighShelf]);
        assert_eq!(parsed.curve.bands[1].frequency, 2_168.0);
        assert_eq!(parse(&write(&parsed.curve)).unwrap().curve, parsed.curve);
        assert_eq!(parse("GraphicEQ: 20 -1; 21 -1"), None);
    }
}
