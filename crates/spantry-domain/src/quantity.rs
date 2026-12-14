//! Amounts of food with a unit: mass, volume or a count of pieces.
//!
//! A quantity is stored as a whole number of thousandths of its dimension's
//! base unit (gram, millilitre or piece), which holds half a teaspoon or
//! half an onion exactly. Quantities of different dimensions never convert
//! into each other here; that needs per-product knowledge.

use std::fmt;
use std::str::FromStr;

/// What a quantity measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dimension {
    /// Base unit: gram.
    Mass,
    /// Base unit: millilitre.
    Volume,
    /// Base unit: piece (`st`).
    Count,
}

impl Dimension {
    /// The name of the base unit, as stored and as accepted by [`Quantity::from_str`].
    #[must_use]
    pub fn base_unit(self) -> &'static str {
        match self {
            Dimension::Mass => "g",
            Dimension::Volume => "ml",
            Dimension::Count => "st",
        }
    }

    /// Parses a base unit name back into its dimension.
    ///
    /// # Errors
    /// [`QuantityError::UnknownUnit`] when `unit` is not a base unit.
    pub fn from_base_unit(unit: &str) -> Result<Self, QuantityError> {
        match unit {
            "g" => Ok(Dimension::Mass),
            "ml" => Ok(Dimension::Volume),
            "st" => Ok(Dimension::Count),
            other => Err(QuantityError::UnknownUnit(other.to_owned())),
        }
    }

    /// Units shown to the user, largest first, as (name, thousandths of the base unit).
    fn display_units(self) -> &'static [(&'static str, u64)] {
        match self {
            Dimension::Mass => &[("kg", 1_000_000), ("g", 1000)],
            Dimension::Volume => &[("l", 1_000_000), ("dl", 100_000), ("ml", 1000)],
            Dimension::Count => &[("st", 1000)],
        }
    }
}

/// Every unit accepted when parsing, as (name, dimension, thousandths of the base unit).
const UNITS: &[(&str, Dimension, u64)] = &[
    ("kg", Dimension::Mass, 1_000_000),
    ("hg", Dimension::Mass, 100_000),
    ("g", Dimension::Mass, 1000),
    ("l", Dimension::Volume, 1_000_000),
    ("dl", Dimension::Volume, 100_000),
    ("cl", Dimension::Volume, 10_000),
    ("msk", Dimension::Volume, 15_000),
    ("tsk", Dimension::Volume, 5000),
    ("krm", Dimension::Volume, 1000),
    ("ml", Dimension::Volume, 1000),
    ("st", Dimension::Count, 1000),
];

/// Fractions written as one character, as (character, numerator, denominator).
const VULGAR_FRACTIONS: &[(char, u64, u64)] = &[
    ('½', 1, 2),
    ('¼', 1, 4),
    ('¾', 3, 4),
    ('⅓', 1, 3),
    ('⅔', 2, 3),
];

/// An amount in thousandths of a dimension's base unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Quantity {
    dimension: Dimension,
    thousandths: u64,
}

/// Why a quantity could not be parsed or combined.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QuantityError {
    #[error("{0:?} is not an amount followed by a unit, such as \"1,5 l\", \"500 g\" or \"½ tsk\"")]
    Malformed(String),
    #[error("unknown unit {0:?}; known units are kg, hg, g, l, dl, cl, msk, tsk, krm, ml and st")]
    UnknownUnit(String),
    #[error("{0:?} is nothing; give an amount above zero")]
    Zero(String),
    #[error("{0:?} is finer than a thousandth of a gram, millilitre or piece")]
    TooPrecise(String),
    #[error(
        "cannot combine {left} with {right}: one is {left_dimension:?}, the other {right_dimension:?}"
    )]
    DimensionMismatch {
        left: Quantity,
        right: Quantity,
        left_dimension: Dimension,
        right_dimension: Dimension,
    },
    #[error("cannot take {wanted} when only {available} is left")]
    NotEnough {
        available: Quantity,
        wanted: Quantity,
    },
    #[error("{0} is too large to work with")]
    Overflow(String),
}

impl Quantity {
    /// A quantity of `thousandths` thousandths of the base unit of `dimension`.
    #[must_use]
    pub const fn from_thousandths(dimension: Dimension, thousandths: u64) -> Self {
        Quantity {
            dimension,
            thousandths,
        }
    }

    #[must_use]
    pub fn dimension(self) -> Dimension {
        self.dimension
    }

    /// The amount in thousandths of the dimension's base unit.
    #[must_use]
    pub fn thousandths(self) -> u64 {
        self.thousandths
    }

    #[must_use]
    pub fn is_zero(self) -> bool {
        self.thousandths == 0
    }

    /// What is left after taking `taken` from `self`.
    ///
    /// # Errors
    /// [`QuantityError::DimensionMismatch`] when the dimensions differ, and
    /// [`QuantityError::NotEnough`] when `taken` is larger than `self`.
    pub fn checked_sub(self, taken: Quantity) -> Result<Quantity, QuantityError> {
        self.same_dimension(taken)?;
        let thousandths =
            self.thousandths
                .checked_sub(taken.thousandths)
                .ok_or(QuantityError::NotEnough {
                    available: self,
                    wanted: taken,
                })?;
        Ok(Quantity::from_thousandths(self.dimension, thousandths))
    }

    /// The sum of two quantities of the same dimension.
    ///
    /// # Errors
    /// [`QuantityError::DimensionMismatch`] when the dimensions differ, and
    /// [`QuantityError::Overflow`] when the sum does not fit.
    pub fn checked_add(self, other: Quantity) -> Result<Quantity, QuantityError> {
        self.same_dimension(other)?;
        let thousandths = self
            .thousandths
            .checked_add(other.thousandths)
            .ok_or_else(|| QuantityError::Overflow(format!("{self} plus {other}")))?;
        Ok(Quantity::from_thousandths(self.dimension, thousandths))
    }

    /// This quantity scaled by `numerator / denominator`, rounded to the
    /// nearest thousandth of the base unit, in `dimension`.
    ///
    /// # Errors
    /// [`QuantityError::Overflow`] when the result does not fit.
    ///
    /// # Panics
    /// When `denominator` is zero.
    pub fn scaled(
        self,
        numerator: u64,
        denominator: u64,
        dimension: Dimension,
    ) -> Result<Quantity, QuantityError> {
        assert_ne!(denominator, 0, "a scale needs a non-zero denominator");
        let product = u128::from(self.thousandths) * u128::from(numerator);
        let rounded = (product + u128::from(denominator) / 2) / u128::from(denominator);
        let thousandths = u64::try_from(rounded).map_err(|_| {
            QuantityError::Overflow(format!("{self} times {numerator}/{denominator}"))
        })?;
        Ok(Quantity::from_thousandths(dimension, thousandths))
    }

    fn same_dimension(self, other: Quantity) -> Result<(), QuantityError> {
        if self.dimension == other.dimension {
            Ok(())
        } else {
            Err(QuantityError::DimensionMismatch {
                left: self,
                right: other,
                left_dimension: self.dimension,
                right_dimension: other.dimension,
            })
        }
    }
}

/// A non-negative number as written: a decimal or a fraction.
struct Number {
    numerator: u64,
    denominator: u64,
    /// Whether rounding to a thousandth is acceptable (fractions such as ⅓
    /// cannot be written exactly; a decimal with too many digits can).
    may_round: bool,
}

/// Splits `text` into the leading number and the rest.
///
/// Accepts "2", "1,5", "1.5", "1/2", "½" and "1½".
fn split_number(text: &str) -> Option<(Number, &str)> {
    let end = text
        .char_indices()
        .find(|&(_, c)| {
            !(c.is_ascii_digit() || c == ',' || c == '.' || c == '/' || vulgar(c).is_some())
        })
        .map_or(text.len(), |(index, _)| index);
    let (written, rest) = text.split_at(end);
    parse_number(written).map(|number| (number, rest))
}

fn vulgar(c: char) -> Option<(u64, u64)> {
    VULGAR_FRACTIONS
        .iter()
        .find(|(character, _, _)| *character == c)
        .map(|&(_, numerator, denominator)| (numerator, denominator))
}

fn digits(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn parse_number(written: &str) -> Option<Number> {
    if let Some(last) = written.chars().last()
        && let Some((numerator, denominator)) = vulgar(last)
    {
        let whole = &written[..written.len() - last.len_utf8()];
        let whole = if whole.is_empty() { 0 } else { digits(whole)? };
        return Some(Number {
            numerator: whole.checked_mul(denominator)?.checked_add(numerator)?,
            denominator,
            may_round: true,
        });
    }
    if let Some((numerator, denominator)) = written.split_once('/') {
        let denominator = digits(denominator)?;
        if denominator == 0 {
            return None;
        }
        return Some(Number {
            numerator: digits(numerator)?,
            denominator,
            may_round: true,
        });
    }
    let (whole, fraction) = written.split_once([',', '.']).unwrap_or((written, ""));
    let whole = digits(whole)?;
    if fraction.is_empty() {
        return Some(Number {
            numerator: whole,
            denominator: 1,
            may_round: false,
        });
    }
    let denominator = 10u64.checked_pow(u32::try_from(fraction.len()).ok()?)?;
    Some(Number {
        numerator: whole
            .checked_mul(denominator)?
            .checked_add(digits(fraction)?)?,
        denominator,
        may_round: false,
    })
}

impl Quantity {
    /// Parses a quantity at the start of `text` and returns it with the rest
    /// of the text, so "500 g köttfärs" gives 500 g and "köttfärs".
    ///
    /// # Errors
    /// The same errors as [`Quantity::from_str`].
    pub fn parse_prefix(text: &str) -> Result<(Quantity, &str), QuantityError> {
        Self::parse_prefix_as(text, false)
    }

    /// Like [`Quantity::parse_prefix`], but a number followed by a word that
    /// is not a unit counts pieces, so "3 ägg" gives 3 st and "ägg".
    ///
    /// # Errors
    /// The same errors as [`Quantity::from_str`], except that an unknown unit
    /// is read as the start of the rest.
    pub fn parse_prefix_counting(text: &str) -> Result<(Quantity, &str), QuantityError> {
        Self::parse_prefix_as(text, true)
    }

    fn parse_prefix_as(
        text: &str,
        count_without_unit: bool,
    ) -> Result<(Quantity, &str), QuantityError> {
        let malformed = || QuantityError::Malformed(text.to_owned());
        let (number, rest) = split_number(text.trim_start()).ok_or_else(malformed)?;
        let rest = rest.trim_start();
        let unit_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let (unit, after_unit) = rest.split_at(unit_end);
        if unit.is_empty() {
            return Err(malformed());
        }
        let lower = unit.to_lowercase();
        let (dimension, factor, rest) = match UNITS.iter().find(|(name, _, _)| *name == lower) {
            Some(&(_, dimension, factor)) => (dimension, factor, after_unit),
            None if count_without_unit => (Dimension::Count, 1000, rest),
            None => return Err(QuantityError::UnknownUnit(lower)),
        };

        let product = u128::from(number.numerator) * u128::from(factor);
        let denominator = u128::from(number.denominator);
        if !number.may_round && product % denominator != 0 {
            return Err(QuantityError::TooPrecise(text.trim().to_owned()));
        }
        let thousandths = u64::try_from((product + denominator / 2) / denominator)
            .map_err(|_| QuantityError::Overflow(text.trim().to_owned()))?;
        if thousandths == 0 {
            return Err(QuantityError::Zero(text.trim().to_owned()));
        }
        Ok((
            Quantity::from_thousandths(dimension, thousandths),
            rest.trim_start(),
        ))
    }
}

impl FromStr for Quantity {
    type Err = QuantityError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let (quantity, rest) = Quantity::parse_prefix(text)?;
        if rest.is_empty() {
            Ok(quantity)
        } else {
            Err(QuantityError::Malformed(text.to_owned()))
        }
    }
}

impl fmt::Display for Quantity {
    /// Shows the largest unit that fits the amount with at most two decimals,
    /// falling back to the base unit with up to three.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let units = self.dimension.display_units();
        let &(name, size) = units
            .iter()
            .find(|&&(_, size)| {
                self.thousandths >= size && self.thousandths.is_multiple_of(size / 100)
            })
            .unwrap_or(&units[units.len() - 1]);
        let whole = self.thousandths / size;
        let thousandths_of_unit = (self.thousandths % size) * 1000 / size;
        if thousandths_of_unit == 0 {
            write!(f, "{whole} {name}")
        } else {
            let decimals = format!("{thousandths_of_unit:03}");
            write!(f, "{whole},{} {name}", decimals.trim_end_matches('0'))
        }
    }
}
