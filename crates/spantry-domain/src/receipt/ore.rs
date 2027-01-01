use std::fmt;
use std::iter::Sum;
use std::str::FromStr;

/// An amount of money in öre, negative for a discount.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ore(pub i64);

/// A price that could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0:?} is not a price in kronor, such as \"21,90\"")]
pub struct OreError(pub String);

impl FromStr for Ore {
    type Err = OreError;

    /// Parses kronor with at most two decimals, with a comma or a point.
    /// Spaces group the digits of a large amount, and mean nothing.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let error = || OreError(text.to_owned());
        let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let (negative, digits) = match compact.strip_prefix(['-', '−']) {
            Some(rest) => (true, rest),
            None => (false, compact.as_str()),
        };
        let (kronor, decimals) = digits.split_once([',', '.']).unwrap_or((digits, "0"));
        let all_digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        if !all_digits(kronor) || !all_digits(decimals) || decimals.len() > 2 {
            return Err(error());
        }
        let kronor: i64 = kronor.parse().map_err(|_| error())?;
        let cents: i64 = format!("{decimals:0<2}").parse().map_err(|_| error())?;
        let ore = kronor
            .checked_mul(100)
            .and_then(|ore| ore.checked_add(cents))
            .ok_or_else(error)?;
        Ok(Ore(if negative { -ore } else { ore }))
    }
}

impl fmt::Display for Ore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let ore = self.0.unsigned_abs();
        write!(f, "{sign}{},{:02}", ore / 100, ore % 100)
    }
}

impl Sum for Ore {
    fn sum<I: Iterator<Item = Ore>>(amounts: I) -> Self {
        Ore(amounts.fold(0, |sum, Ore(ore)| sum.saturating_add(ore)))
    }
}
