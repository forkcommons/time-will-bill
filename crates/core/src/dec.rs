//! Exact decimals. `Dec4` counts ten-thousandths, `Dec8` hundred-millionths, both in an `i64`.
//! There is no float math: every operation is done on integers and reports when a number gets too large.
//! Rounding is half-up, away from zero.
//!
//! There are no `+ - * /` operators on purpose: use `add`, `sub`, `mul_round`, `div`, which return an error
//! in place of a wrong number.

use std::fmt;
use std::str::FromStr;

use rusqlite::types::{FromSql, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use serde::de::{self, Deserialize, Deserializer, Visitor};
use serde::{Serialize, Serializer};

use crate::error::{Error, Result};

/// The codes of ISO 4217 that are in use.
const CURRENCIES: &str = "AED AFN ALL AMD ANG AOA ARS AUD AWG AZN BAM BBD BDT BGN BHD BIF BMD BND BOB BRL \
BSD BTN BWP BYN BZD CAD CDF CHF CLP CNY COP CRC CUC CUP CVE CZK DJF DKK DOP DZD EGP ERN ETB EUR FJD FKP \
GBP GEL GHS GIP GMD GNF GTQ GYD HKD HNL HRK HTG HUF IDR ILS INR IQD IRR ISK JMD JOD JPY KES KGS KHR KMF \
KPW KRW KWD KYD KZT LAK LBP LKR LRD LSL LYD MAD MDL MGA MKD MMK MNT MOP MRU MUR MVR MWK MXN MYR MZN NAD \
NGN NIO NOK NPR NZD OMR PAB PEN PGK PHP PKR PLN PYG QAR RON RSD RUB RWF SAR SBD SCR SDG SEK SGD SHP SLE \
SOS SRD SSP STN SVC SYP SZL THB TJS TMT TND TOP TRY TTD TWD TZS UAH UGX USD UYU UZS VED VES VND VUV WST \
XAF XCD XCG XOF XPF YER ZAR ZMW ZWG";

/// True for a code of ISO 4217 in capital letters.
pub fn is_currency(code: &str) -> bool {
    code.len() == 3 && CURRENCIES.split_whitespace().any(|c| c == code)
}

/// Decimals of the money of a currency (ISO 4217).
pub fn currency_decimals(code: &str) -> u32 {
    match code.to_ascii_uppercase().as_str() {
        "BIF" | "CLP" | "DJF" | "GNF" | "ISK" | "JPY" | "KMF" | "KRW" | "PYG" | "RWF" | "UGX"
        | "VND" | "VUV" | "XAF" | "XOF" | "XPF" => 0,
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        _ => 2,
    }
}

/// A rate as text: as many decimals as it has, at least `min_decimals` and at most four.
/// For money rates `min_decimals` is the currency's decimals; 33.3333 EUR is "33.3333",
/// 100 EUR is "100.00", 10 BHD is "10.000" and 10 JPY is "10".
pub fn rate_text(value: Dec4, min_decimals: u32) -> String {
    show_fixed(value.raw(), 4, min_decimals.min(4))
}

fn too_large() -> Error {
    Error::invalid("This number is too large.")
}

/// `n / d`, half away from zero.
fn div_round(n: i128, d: i128) -> Result<i128> {
    if d == 0 {
        return Err(Error::invalid("Division by zero."));
    }
    let q = n / d;
    let r = n % d;
    if r.unsigned_abs() * 2 >= d.unsigned_abs() {
        Ok(q + n.signum() * d.signum())
    } else {
        Ok(q)
    }
}

fn narrow(v: i128) -> Result<i64> {
    i64::try_from(v).map_err(|_| too_large())
}

/// Reads "-12.5", "12", ".5" into a count of `10^-places`. More decimals than that are rounded.
fn parse_fixed(text: &str, places: u32) -> Result<i64> {
    let bad = || Error::invalid("Enter a number, like 12.50.");
    let t = text.trim();
    let (negative, t) = match t.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let (whole, fraction) = t.split_once('.').unwrap_or((t, ""));
    if (whole.is_empty() && fraction.is_empty())
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err(bad());
    }
    let scale = 10i128.pow(places);
    let mut value: i128 = 0;
    for b in whole.bytes() {
        value = value
            .checked_mul(10)
            .and_then(|v| v.checked_add((b - b'0') as i128))
            .ok_or_else(too_large)?;
    }
    value = value.checked_mul(scale).ok_or_else(too_large)?;
    let mut unit = scale;
    for (i, b) in fraction.bytes().enumerate() {
        if i == places as usize {
            if b >= b'5' {
                value += 1;
            }
            break;
        }
        unit /= 10;
        value += (b - b'0') as i128 * unit;
    }
    narrow(if negative { -value } else { value })
}

fn show_fixed(raw: i64, places: u32, at_least: u32) -> String {
    let scale = 10u64.pow(places);
    let a = raw.unsigned_abs();
    let mut fraction = format!("{:0width$}", a % scale, width = places as usize);
    while fraction.len() > at_least as usize && fraction.ends_with('0') {
        fraction.pop();
    }
    let sign = if raw < 0 { "-" } else { "" };
    if fraction.is_empty() {
        format!("{sign}{}", a / scale)
    } else {
        format!("{sign}{}.{fraction}", a / scale)
    }
}

macro_rules! fixed {
    ($name:ident, $places:expr, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(i64);

        // Fallible on purpose, so not the operator traits.
        #[allow(clippy::should_implement_trait)]
        impl $name {
            pub const ZERO: $name = $name(0);
            pub const MAX: $name = $name(i64::MAX);
            pub const MIN: $name = $name(i64::MIN);
            pub const SCALE: i64 = 10i64.pow($places);

            /// From the integer as stored in the database.
            pub const fn from_raw(raw: i64) -> Self {
                Self(raw)
            }

            /// The integer as stored in the database.
            pub const fn raw(self) -> i64 {
                self.0
            }

            pub fn from_int(v: i64) -> Result<Self> {
                v.checked_mul(Self::SCALE).map(Self).ok_or_else(too_large)
            }

            /// Extra decimals are rounded half away from zero.
            pub fn parse(text: &str) -> Result<Self> {
                parse_fixed(text, $places).map(Self)
            }

            pub fn add(self, other: Self) -> Result<Self> {
                self.0.checked_add(other.0).map(Self).ok_or_else(too_large)
            }

            pub fn sub(self, other: Self) -> Result<Self> {
                self.0.checked_sub(other.0).map(Self).ok_or_else(too_large)
            }

            pub fn neg(self) -> Result<Self> {
                self.0.checked_neg().map(Self).ok_or_else(too_large)
            }

            pub fn sum(values: impl IntoIterator<Item = Self>) -> Result<Self> {
                values.into_iter().try_fold(Self::ZERO, Self::add)
            }

            pub fn is_zero(self) -> bool {
                self.0 == 0
            }

            pub fn is_negative(self) -> bool {
                self.0 < 0
            }

            /// Rounded to `decimals` places, half away from zero.
            pub fn round_to(self, decimals: u32) -> Result<Self> {
                if decimals >= $places {
                    return Ok(self);
                }
                let step = 10i128.pow($places - decimals);
                narrow(div_round(self.0 as i128, step)? * step).map(Self)
            }

            /// Text with exactly `decimals` places: "12.50".
            pub fn format(self, decimals: u32) -> Result<String> {
                Ok(show_fixed(
                    self.round_to(decimals)?.0,
                    $places,
                    decimals.min($places),
                ))
            }
        }

        impl fmt::Display for $name {
            /// The shortest exact text: "12.5".
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.pad(&show_fixed(self.0, $places, 0))
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{self}")
            }
        }

        impl FromStr for $name {
            type Err = Error;
            fn from_str(s: &str) -> Result<Self> {
                Self::parse(s)
            }
        }

        /// A JSON number, as the old API. A whole number is written exactly. A fraction goes through the
        /// nearest double, which prints the same digits up to 15 digits in all (99 999 999 999.9999).
        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
                if self.0 % Self::SCALE == 0 {
                    s.serialize_i64(self.0 / Self::SCALE)
                } else {
                    s.serialize_f64(self.0 as f64 / Self::SCALE as f64)
                }
            }
        }

        /// A JSON number or string.
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
                struct V;
                impl Visitor<'_> for V {
                    type Value = $name;
                    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                        f.write_str("a number")
                    }
                    fn visit_i64<E: de::Error>(self, v: i64) -> std::result::Result<$name, E> {
                        $name::from_int(v).map_err(|e| E::custom(e.message))
                    }
                    fn visit_u64<E: de::Error>(self, v: u64) -> std::result::Result<$name, E> {
                        let v =
                            i64::try_from(v).map_err(|_| E::custom("This number is too large."))?;
                        self.visit_i64(v)
                    }
                    fn visit_f64<E: de::Error>(self, v: f64) -> std::result::Result<$name, E> {
                        if !v.is_finite() {
                            return Err(E::custom("Enter a number."));
                        }
                        // The shortest text of the double is the text that was sent (up to 15 digits).
                        self.visit_str(&format!("{v}"))
                    }
                    fn visit_str<E: de::Error>(self, v: &str) -> std::result::Result<$name, E> {
                        $name::parse(v).map_err(|e| E::custom(e.message))
                    }
                }
                d.deserialize_any(V)
            }
        }

        impl ToSql for $name {
            fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
                Ok(self.0.into())
            }
        }

        impl FromSql for $name {
            fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
                i64::column_result(v).map(Self)
            }
        }

        impl ts_rs::TS for $name {
            type WithoutGenerics = Self;
            type OptionInnerType = Self;
            fn name(_: &ts_rs::Config) -> String {
                "number".to_owned()
            }
            fn inline(c: &ts_rs::Config) -> String {
                Self::name(c)
            }
        }
    };
}

fixed!(
    Dec4,
    4,
    "An exact number with four decimals: prices, amounts, hours, quantities, percentages."
);
fixed!(
    Dec8,
    8,
    "An exact number with eight decimals: exchange rates."
);

#[allow(clippy::should_implement_trait)]
impl Dec4 {
    /// Product rounded once, to four decimals.
    pub fn mul(self, other: Dec4) -> Result<Dec4> {
        self.mul_round(other, 4)
    }

    /// Product rounded once, to `decimals` places. Use this for money: `qty.mul_round(price, 2)`.
    /// Rounding the four-decimal product a second time can give a different cent.
    pub fn mul_round(self, other: Dec4, decimals: u32) -> Result<Dec4> {
        let places = decimals.min(4);
        let step = 10i128.pow(8 - places);
        let q = div_round(self.0 as i128 * other.0 as i128, step)?;
        narrow(q * 10i128.pow(4 - places)).map(Dec4)
    }

    pub fn div(self, other: Dec4) -> Result<Dec4> {
        narrow(div_round(self.0 as i128 * 10_000, other.0 as i128)?).map(Dec4)
    }

    /// Quotient rounded once, to `decimals` places.
    pub fn div_to(self, other: Dec4, decimals: u32) -> Result<Dec4> {
        let step = 10i128.pow(4 - decimals.min(4));
        let n = self.0 as i128 * 10_000;
        let d = (other.0 as i128).checked_mul(step).ok_or_else(too_large)?;
        narrow(div_round(n, d)? * step).map(Dec4)
    }

    /// `self` as a percentage of `whole`, rounded once to `decimals` places.
    pub fn percent_of(self, whole: Dec4, decimals: u32) -> Result<Dec4> {
        let step = 10i128.pow(4 - decimals.min(4));
        let n = self.0 as i128 * 1_000_000;
        let d = (whole.0 as i128).checked_mul(step).ok_or_else(too_large)?;
        narrow(div_round(n, d)? * step).map(Dec4)
    }

    /// `self * percent / 100`, rounded once to `decimals` places.
    pub fn percent(self, percent: Dec4, decimals: u32) -> Result<Dec4> {
        let places = decimals.min(4);
        let step = 10i128.pow(10 - places);
        let q = div_round(self.0 as i128 * percent.0 as i128, step)?;
        narrow(q * 10i128.pow(4 - places)).map(Dec4)
    }

    /// Rounded to the decimals of the currency.
    pub fn round_currency(self, currency: &str) -> Result<Dec4> {
        self.round_to(currency_decimals(currency))
    }

    /// Seconds as decimal hours, four decimals.
    pub fn hours_from_seconds(seconds: i64) -> Result<Dec4> {
        narrow(div_round(seconds as i128 * 10_000, 3600)?).map(Dec4)
    }

    /// Exchange: `self * rate`, rounded once to `decimals` places.
    pub fn convert(self, rate: Dec8, decimals: u32) -> Result<Dec4> {
        let places = decimals.min(4);
        let step = 10i128.pow(12 - places);
        let q = div_round(self.0 as i128 * rate.0 as i128, step)?;
        narrow(q * 10i128.pow(4 - places)).map(Dec4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Dec4 {
        Dec4::parse(s).unwrap()
    }

    #[test]
    fn text_is_read_and_written_exactly() {
        for s in [
            "0",
            "12.5",
            "-12.5",
            "0.0001",
            "-0.0001",
            "100",
            "922337203685477.5807",
            "-922337203685477.5808",
        ] {
            assert_eq!(d(s).to_string(), s);
        }
        assert_eq!(d(".5").to_string(), "0.5");
        assert_eq!(d("+3.").to_string(), "3");
        for bad in ["", ".", "-", "1e3", "1,5", "abc", "1.2.3", "--1", "NaN"] {
            assert!(Dec4::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn rounding_is_half_away_from_zero() {
        assert_eq!(d("1.00005"), d("1.0001"));
        assert_eq!(d("-1.00005"), d("-1.0001"));
        assert_eq!(d("1.00004999"), d("1"));
        assert_eq!(d("2.345").round_to(2).unwrap(), d("2.35"));
        assert_eq!(d("-2.345").round_to(2).unwrap(), d("-2.35"));
        assert_eq!(d("-2.3449").round_to(2).unwrap(), d("-2.34"));
        // MONEY.md: half up, away from zero, with no way through float.
        assert_eq!(d("2.675").round_currency("EUR").unwrap(), d("2.68"));
        assert_eq!(d("-2.675").round_currency("EUR").unwrap(), d("-2.68"));
        assert_eq!(d("1.0005").round_currency("BHD").unwrap(), d("1.001"));
        assert_eq!(d("2.5").round_currency("JPY").unwrap(), d("3"));
        assert_eq!(d("-2.5").round_currency("JPY").unwrap(), d("-3"));
        assert_eq!(d("1.2345").round_currency("KWD").unwrap(), d("1.235"));
        assert_eq!(d("1.2345").round_currency("eur").unwrap(), d("1.23"));
        assert_eq!(d("1.2").format(2).unwrap(), "1.20");
        assert_eq!(d("-0.005").format(2).unwrap(), "-0.01");
        assert_eq!(d("7").format(0).unwrap(), "7");
    }

    #[test]
    fn products_are_rounded_once() {
        // 0.0099 * 0.505 = 0.00499950: once to cents is 0.00, twice would give 0.01.
        assert_eq!(d("0.0099").mul_round(d("0.505"), 2).unwrap(), Dec4::ZERO);
        assert_eq!(d("0.0099").mul(d("0.505")).unwrap(), d("0.005"));
        assert_eq!(d("1.5").mul_round(d("-99.99"), 2).unwrap(), d("-149.99"));
        assert_eq!(d("200").percent(d("21"), 2).unwrap(), d("42"));
        assert_eq!(d("0.5").percent(d("1"), 2).unwrap(), d("0.01"));
        assert_eq!(d("-0.5").percent(d("1"), 2).unwrap(), d("-0.01"));
        assert_eq!(
            d("100")
                .convert(Dec8::parse("1.08345678").unwrap(), 2)
                .unwrap(),
            d("108.35")
        );
        assert_eq!(d("10").div(d("3")).unwrap(), d("3.3333"));
        assert_eq!(d("-10").div(d("6")).unwrap(), d("-1.6667"));
        assert_eq!(d("10").div_to(d("3"), 2).unwrap(), d("3.33"));
        assert_eq!(d("-0.01").div_to(d("2"), 2).unwrap(), d("-0.01"));
        assert_eq!(d("1").percent_of(d("3"), 1).unwrap(), d("33.3"));
        assert_eq!(d("-2").percent_of(d("3"), 1).unwrap(), d("-66.7"));
        assert!(d("1").percent_of(Dec4::ZERO, 1).is_err());
        assert_eq!(Dec4::hours_from_seconds(5400).unwrap(), d("1.5"));
        assert_eq!(Dec4::hours_from_seconds(-1).unwrap(), d("-0.0003"));
    }

    #[test]
    fn too_large_is_an_error_and_never_a_wrong_number() {
        assert!(Dec4::MAX.add(d("0.0001")).is_err());
        assert!(Dec4::MIN.sub(d("0.0001")).is_err());
        assert!(Dec4::MIN.neg().is_err());
        assert!(Dec4::MAX.mul(d("2")).is_err());
        assert!(Dec4::MAX.div(d("0.5")).is_err());
        assert!(Dec4::MAX.round_to(0).is_err());
        assert!(Dec4::from_int(i64::MAX).is_err());
        assert!(Dec4::parse("922337203685477.5808").is_err());
        assert!(Dec4::parse(&"9".repeat(60)).is_err());
        assert!(d("1").div(Dec4::ZERO).is_err());
        assert_eq!(Dec4::MAX.mul(d("1")).unwrap(), Dec4::MAX);
        assert_eq!(Dec4::MIN.mul(d("1")).unwrap(), Dec4::MIN);
    }

    #[test]
    fn json_is_a_number_out_and_number_or_text_in() {
        for s in [
            "0",
            "0.1",
            "-0.0001",
            "12.5",
            "-1234567.8901",
            "99999999999.9999",
            "-99999999999.9999",
            "922337203685477",
        ] {
            let json = serde_json::to_string(&d(s)).unwrap();
            assert_eq!(json.trim_end_matches(".0"), s);
            assert_eq!(serde_json::from_str::<Dec4>(&json).unwrap(), d(s), "{s}");
            // Through `Value`, as the price filter does.
            let v = serde_json::to_value(d(s)).unwrap();
            let again: serde_json::Value = serde_json::from_str(&v.to_string()).unwrap();
            assert_eq!(serde_json::from_value::<Dec4>(again).unwrap(), d(s), "{s}");
        }
        assert_eq!(
            serde_json::from_str::<Dec4>("\"-7.25\"").unwrap(),
            d("-7.25")
        );
        assert_eq!(serde_json::from_str::<Dec4>("1e3").unwrap(), d("1000"));
        assert!(serde_json::from_str::<Dec4>("\"x\"").is_err());
        assert!(serde_json::from_str::<Dec4>("1e300").is_err());
        assert!(serde_json::from_str::<Dec4>("true").is_err());
    }
}
