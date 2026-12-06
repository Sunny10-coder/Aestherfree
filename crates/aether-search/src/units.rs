//! Unit and currency conversion, entirely offline.
//!
//! Currency rates are a bundled snapshot with an explicit `as_of` date. The launcher
//! labels them as such; it must never imply a live rate it does not have.

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dimension {
    Length,
    Mass,
    Data,
    Time,
    Speed,
    Volume,
    Temperature,
    Area,
}

#[derive(Clone, Copy, Debug)]
pub struct UnitDef {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub dimension: Dimension,
    /// Multiplier to the dimension's base unit (metre, kilogram, byte, second...).
    pub factor: f64,
}

pub const UNITS: &[UnitDef] = &[
    // Length (base: metre)
    UnitDef {
        name: "m",
        aliases: &["meter", "metre", "meters", "metres"],
        dimension: Dimension::Length,
        factor: 1.0,
    },
    UnitDef {
        name: "km",
        aliases: &["kilometer", "kilometre", "kilometers", "kilometres"],
        dimension: Dimension::Length,
        factor: 1000.0,
    },
    UnitDef {
        name: "cm",
        aliases: &["centimeter", "centimetre"],
        dimension: Dimension::Length,
        factor: 0.01,
    },
    UnitDef {
        name: "mm",
        aliases: &["millimeter", "millimetre"],
        dimension: Dimension::Length,
        factor: 0.001,
    },
    UnitDef {
        name: "mi",
        aliases: &["mile", "miles"],
        dimension: Dimension::Length,
        factor: 1609.344,
    },
    UnitDef {
        name: "ft",
        aliases: &["foot", "feet"],
        dimension: Dimension::Length,
        factor: 0.3048,
    },
    UnitDef {
        name: "in",
        aliases: &["inch", "inches"],
        dimension: Dimension::Length,
        factor: 0.0254,
    },
    UnitDef {
        name: "yd",
        aliases: &["yard", "yards"],
        dimension: Dimension::Length,
        factor: 0.9144,
    },
    UnitDef {
        name: "nmi",
        aliases: &["nauticalmile"],
        dimension: Dimension::Length,
        factor: 1852.0,
    },
    // Mass (base: kilogram)
    UnitDef {
        name: "kg",
        aliases: &["kilogram", "kilograms"],
        dimension: Dimension::Mass,
        factor: 1.0,
    },
    UnitDef {
        name: "g",
        aliases: &["gram", "grams"],
        dimension: Dimension::Mass,
        factor: 0.001,
    },
    UnitDef {
        name: "mg",
        aliases: &["milligram"],
        dimension: Dimension::Mass,
        factor: 1e-6,
    },
    UnitDef {
        name: "lb",
        aliases: &["pound", "pounds", "lbs"],
        dimension: Dimension::Mass,
        factor: 0.45359237,
    },
    UnitDef {
        name: "oz",
        aliases: &["ounce", "ounces"],
        dimension: Dimension::Mass,
        factor: 0.028349523125,
    },
    UnitDef {
        name: "t",
        aliases: &["tonne", "tonnes"],
        dimension: Dimension::Mass,
        factor: 1000.0,
    },
    // Data (base: byte), decimal and binary prefixes kept distinct
    UnitDef {
        name: "b",
        aliases: &["byte", "bytes"],
        dimension: Dimension::Data,
        factor: 1.0,
    },
    UnitDef {
        name: "kb",
        aliases: &["kilobyte", "kilobytes"],
        dimension: Dimension::Data,
        factor: 1e3,
    },
    UnitDef {
        name: "mb",
        aliases: &["megabyte", "megabytes"],
        dimension: Dimension::Data,
        factor: 1e6,
    },
    UnitDef {
        name: "gb",
        aliases: &["gigabyte", "gigabytes"],
        dimension: Dimension::Data,
        factor: 1e9,
    },
    UnitDef {
        name: "tb",
        aliases: &["terabyte", "terabytes"],
        dimension: Dimension::Data,
        factor: 1e12,
    },
    UnitDef {
        name: "kib",
        aliases: &["kibibyte"],
        dimension: Dimension::Data,
        factor: 1024.0,
    },
    UnitDef {
        name: "mib",
        aliases: &["mebibyte"],
        dimension: Dimension::Data,
        factor: 1024.0 * 1024.0,
    },
    UnitDef {
        name: "gib",
        aliases: &["gibibyte"],
        dimension: Dimension::Data,
        factor: 1024.0 * 1024.0 * 1024.0,
    },
    UnitDef {
        name: "tib",
        aliases: &["tebibyte"],
        dimension: Dimension::Data,
        factor: 1_099_511_627_776.0,
    },
    // Time (base: second)
    UnitDef {
        name: "s",
        aliases: &["sec", "second", "seconds"],
        dimension: Dimension::Time,
        factor: 1.0,
    },
    UnitDef {
        name: "min",
        aliases: &["minute", "minutes"],
        dimension: Dimension::Time,
        factor: 60.0,
    },
    UnitDef {
        name: "h",
        aliases: &["hr", "hour", "hours"],
        dimension: Dimension::Time,
        factor: 3600.0,
    },
    UnitDef {
        name: "d",
        aliases: &["day", "days"],
        dimension: Dimension::Time,
        factor: 86_400.0,
    },
    UnitDef {
        name: "wk",
        aliases: &["week", "weeks"],
        dimension: Dimension::Time,
        factor: 604_800.0,
    },
    // Speed (base: metre/second)
    UnitDef {
        name: "mps",
        aliases: &["ms", "meterspersecond"],
        dimension: Dimension::Speed,
        factor: 1.0,
    },
    UnitDef {
        name: "kph",
        aliases: &["kmh", "kmph"],
        dimension: Dimension::Speed,
        factor: 1000.0 / 3600.0,
    },
    UnitDef {
        name: "mph",
        aliases: &["milesperhour"],
        dimension: Dimension::Speed,
        factor: 1609.344 / 3600.0,
    },
    UnitDef {
        name: "knot",
        aliases: &["knots", "kn"],
        dimension: Dimension::Speed,
        factor: 1852.0 / 3600.0,
    },
    // Volume (base: litre)
    UnitDef {
        name: "l",
        aliases: &["liter", "litre", "liters", "litres"],
        dimension: Dimension::Volume,
        factor: 1.0,
    },
    UnitDef {
        name: "ml",
        aliases: &["milliliter", "millilitre"],
        dimension: Dimension::Volume,
        factor: 0.001,
    },
    UnitDef {
        name: "gal",
        aliases: &["gallon", "gallons"],
        dimension: Dimension::Volume,
        factor: 3.785411784,
    },
    UnitDef {
        name: "c",
        aliases: &["cup", "cups"],
        dimension: Dimension::Volume,
        factor: 0.2365882365,
    },
    // Area (base: square metre)
    UnitDef {
        name: "m2",
        aliases: &["sqm"],
        dimension: Dimension::Area,
        factor: 1.0,
    },
    UnitDef {
        name: "ft2",
        aliases: &["sqft"],
        dimension: Dimension::Area,
        factor: 0.09290304,
    },
    UnitDef {
        name: "ha",
        aliases: &["hectare", "hectares"],
        dimension: Dimension::Area,
        factor: 10_000.0,
    },
    UnitDef {
        name: "acre",
        aliases: &["acres"],
        dimension: Dimension::Area,
        factor: 4046.8564224,
    },
    // Temperature (converted specially; factor is to Celsius)
    UnitDef {
        name: "c",
        aliases: &["celsius"],
        dimension: Dimension::Temperature,
        factor: 1.0,
    },
    UnitDef {
        name: "f",
        aliases: &["fahrenheit"],
        dimension: Dimension::Temperature,
        factor: 1.0,
    },
    UnitDef {
        name: "k",
        aliases: &["kelvin"],
        dimension: Dimension::Temperature,
        factor: 1.0,
    },
];

#[derive(Clone, Debug, PartialEq)]
pub enum ConvertError {
    UnknownUnit(String),
    DimensionMismatch(Dimension, Dimension),
    NegativeValue,
}

impl std::fmt::Display for ConvertError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConvertError::UnknownUnit(u) => write!(f, "unknown unit '{u}'"),
            ConvertError::DimensionMismatch(a, b) => write!(f, "cannot convert {a:?} to {b:?}"),
            ConvertError::NegativeValue => write!(f, "value must not be negative"),
        }
    }
}

pub fn lookup(name: &str) -> Option<&'static UnitDef> {
    let n = name.trim().to_lowercase();
    UNITS
        .iter()
        .find(|u| u.name == n || u.aliases.iter().any(|a| *a == n))
}

fn to_celsius(v: f64, unit: &str) -> f64 {
    match unit {
        "f" | "fahrenheit" => (v - 32.0) * 5.0 / 9.0,
        "k" | "kelvin" => v - 273.15,
        _ => v,
    }
}

fn from_celsius(v: f64, unit: &str) -> f64 {
    match unit {
        "f" | "fahrenheit" => v * 9.0 / 5.0 + 32.0,
        "k" | "kelvin" => v + 273.15,
        _ => v,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Conversion {
    pub value: f64,
    pub unit: &'static str,
}

fn lookup_in(name: &str, dimension: Dimension) -> Option<&'static UnitDef> {
    let n = name.trim().to_lowercase();
    UNITS
        .iter()
        .find(|u| u.dimension == dimension && (u.name == n || u.aliases.iter().any(|a| *a == n)))
}

pub fn convert(value: f64, from: &str, to: &str) -> Result<Conversion, ConvertError> {
    let nf = from.trim().to_lowercase();
    let nt = to.trim().to_lowercase();
    // Resolve a consistent dimension first: "c" is both cup and Celsius, so the
    // pairing decides which one the user meant ("c to f" is temperature, "c to l"
    // is volume).
    let pair = match (lookup(&nf), lookup(&nt)) {
        (Some(a), Some(b)) if a.dimension == b.dimension => (a, b),
        _ => match (
            lookup_in(&nf, Dimension::Temperature),
            lookup_in(&nt, Dimension::Temperature),
        ) {
            (Some(a), Some(b)) => (a, b),
            _ => {
                let a = lookup(&nf).ok_or_else(|| ConvertError::UnknownUnit(from.to_string()))?;
                let b = lookup(&nt).ok_or_else(|| ConvertError::UnknownUnit(to.to_string()))?;
                return Err(ConvertError::DimensionMismatch(a.dimension, b.dimension));
            }
        },
    };
    let (f, t) = pair;
    let out = if f.dimension == Dimension::Temperature {
        from_celsius(to_celsius(value, f.name), t.name)
    } else {
        if value < 0.0 {
            return Err(ConvertError::NegativeValue);
        }
        value * f.factor / t.factor
    };
    Ok(Conversion {
        value: out,
        unit: t.name,
    })
}

/// Split `10km` / `10 km` / `-3.5 kg` into an amount and an optional unit.
fn split_amount(input: &str) -> Option<(f64, Option<String>)> {
    let s = input.trim();
    let mut end = 0;
    for (i, c) in s.char_indices() {
        let numeric = c.is_ascii_digit()
            || c == '.'
            || ((c == '-' || c == '+') && i == 0)
            || ((c == 'e' || c == 'E') && end > 0 && !s[..end].contains('e'));
        if numeric {
            end = i + c.len_utf8();
        } else {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    let amount: f64 = s[..end].parse().ok()?;
    let rest = s[end..].trim();
    Some((
        amount,
        if rest.is_empty() {
            None
        } else {
            Some(rest.to_string())
        },
    ))
}

/// Split `X to Y`, `X in Y` or `X -> Y` into its two sides (lowercased).
fn split_sides(input: &str) -> Option<(String, String)> {
    let lower = input.trim().to_lowercase();
    for sep in [" to ", " in ", "->", " into "] {
        if let Some(i) = lower.find(sep) {
            let right = lower[i + sep.len()..].trim().to_string();
            if right.is_empty() {
                return None;
            }
            return Some((lower[..i].trim().to_string(), right));
        }
    }
    None
}

/// Parse natural forms: `10 km to mi`, `10km in mi`, `72 f -> c`.
pub fn parse_and_convert(input: &str) -> Option<Result<Conversion, ConvertError>> {
    let (left, right) = split_sides(input)?;
    let (value, from) = split_amount(&left)?;
    let from = from?;
    Some(convert(value, &from, &right))
}

/// Currency rates bundled with the build. These are *not* live; the UI shows the
/// snapshot date next to every result.
#[derive(Clone, Debug)]
pub struct CurrencyTable {
    /// Units of currency per 1 USD.
    rates: BTreeMap<String, f64>,
    pub as_of: String,
    pub source: &'static str,
}

impl CurrencyTable {
    /// Offline reference snapshot. Callers may replace it with a table parsed from a
    /// user-supplied file; nothing here performs network I/O.
    pub fn offline_snapshot(as_of: impl Into<String>) -> Self {
        let mut rates = BTreeMap::new();
        for (code, rate) in [
            ("USD", 1.0),
            ("EUR", 0.92),
            ("GBP", 0.79),
            ("JPY", 151.0),
            ("CAD", 1.36),
            ("AUD", 1.52),
            ("CHF", 0.88),
            ("CNY", 7.24),
            ("INR", 83.4),
            ("BRL", 5.05),
            ("SEK", 10.6),
            ("NOK", 10.8),
            ("PLN", 3.97),
            ("ZAR", 18.7),
            ("MXN", 16.8),
            ("SGD", 1.34),
            ("NZD", 1.64),
            ("KRW", 1345.0),
        ] {
            rates.insert(code.to_string(), rate);
        }
        Self {
            rates,
            as_of: as_of.into(),
            source: "bundled offline snapshot",
        }
    }

    pub fn rate(&self, code: &str) -> Option<f64> {
        self.rates.get(&code.to_uppercase()).copied()
    }

    pub fn convert(&self, amount: f64, from: &str, to: &str) -> Option<f64> {
        let f = self.rate(from)?;
        let t = self.rate(to)?;
        Some(amount / f * t)
    }

    /// `$100 in EUR`, `100 usd to eur`, `50 eur -> gbp`.
    pub fn parse(&self, input: &str) -> Option<(f64, String, String)> {
        let (left, right) = split_sides(input)?;
        let (mut amount_text, mut from) = (left.as_str(), None);
        for (symbol, code) in [
            ("$", "USD"),
            ("\u{20ac}", "EUR"),
            ("\u{00a3}", "GBP"),
            ("\u{00a5}", "JPY"),
        ] {
            if let Some(rest) = amount_text.strip_prefix(symbol) {
                from = Some(code.to_string());
                amount_text = rest.trim_start();
                break;
            }
            if let Some(rest) = amount_text.strip_suffix(symbol) {
                from = Some(code.to_string());
                amount_text = rest.trim_end();
                break;
            }
        }
        let (amount, unit) = split_amount(amount_text)?;
        let from = unit.or(from)?.to_uppercase();
        let to = right.trim().to_uppercase();
        if self.rate(&from).is_none() || self.rate(&to).is_none() {
            return None;
        }
        Some((amount, from, to))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_conversions_are_exact_enough() {
        let r = convert(10.0, "km", "mi").unwrap();
        assert!((r.value - 6.2137).abs() < 0.001, "{r:?}");
        let r = convert(1.0, "m", "cm").unwrap();
        assert_eq!(r.value, 100.0);
        let r = convert(5280.0, "ft", "mi").unwrap();
        assert!((r.value - 1.0).abs() < 1e-9);
    }

    #[test]
    fn data_units_distinguish_decimal_and_binary() {
        assert_eq!(convert(1.0, "kb", "b").unwrap().value, 1000.0);
        assert_eq!(convert(1.0, "kib", "b").unwrap().value, 1024.0);
        assert_eq!(convert(1024.0, "mib", "gib").unwrap().value, 1.0);
    }

    #[test]
    fn temperature_conversion_handles_offsets() {
        assert_eq!(convert(100.0, "c", "f").unwrap().value, 212.0);
        assert_eq!(convert(32.0, "f", "c").unwrap().value, 0.0);
        let k = convert(0.0, "c", "k").unwrap().value;
        assert!((k - 273.15).abs() < 1e-9);
    }

    #[test]
    fn aliases_and_dimension_errors() {
        assert_eq!(convert(1.0, "kilometres", "meters").unwrap().value, 1000.0);
        assert!(matches!(
            convert(1.0, "kg", "km"),
            Err(ConvertError::DimensionMismatch(..))
        ));
        assert!(matches!(
            convert(1.0, "furlong", "m"),
            Err(ConvertError::UnknownUnit(_))
        ));
    }

    #[test]
    fn parses_natural_phrasings() {
        let r = parse_and_convert("10 km to mi").unwrap().unwrap();
        assert!((r.value - 6.2137).abs() < 0.001);
        let r = parse_and_convert("5kg in lb").unwrap().unwrap();
        assert!((r.value - 11.023).abs() < 0.01);
        assert!(parse_and_convert("just some words").is_none());
        assert!(parse_and_convert("10 km").is_none());
    }

    #[test]
    fn currency_round_trips_and_parses() {
        let t = CurrencyTable::offline_snapshot("2026-01-01");
        let eur = t.convert(100.0, "USD", "EUR").unwrap();
        assert!((eur - 92.0).abs() < 0.5);
        let back = t.convert(eur, "EUR", "USD").unwrap();
        assert!((back - 100.0).abs() < 1e-6);
        let (amount, from, to) = t.parse("$100 in eur").unwrap();
        assert_eq!((amount, from.as_str(), to.as_str()), (100.0, "USD", "EUR"));
        assert!(t.parse("100 xyz to eur").is_none());
        assert_eq!(t.as_of, "2026-01-01");
        assert!(t.source.contains("offline"));
    }
}
