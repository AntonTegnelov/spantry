//! Amounts of food with a unit: mass, volume or a count of pieces.
//!
//! A quantity is stored as a whole number of its dimension's base unit
//! (grams, millilitres or pieces). Quantities of different dimensions never
//! convert into each other here; that needs per-product knowledge.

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

    /// Units shown to the user, largest first, as (name, base units per unit).
    fn display_units(self) -> &'static [(&'static str, u64)] {
        match self {
            Dimension::Mass => &[("kg", 1000), ("g", 1)],
            Dimension::Volume => &[("l", 1000), ("dl", 100), ("ml", 1)],
            Dimension::Count => &[("st", 1)],
        }
    }
}

/// Every unit accepted when parsing, as (name, dimension, base units per unit).
const UNITS: &[(&str, Dimension, u64)] = &[
    ("kg", Dimension::Mass, 1000),
    ("hg", Dimension::Mass, 100),
    ("g", Dimension::Mass, 1),
    ("l", Dimension::Volume, 1000),
    ("dl", Dimension::Volume, 100),
    ("cl", Dimension::Volume, 10),
    ("msk", Dimension::Volume, 15),
    ("tsk", Dimension::Volume, 5),
    ("krm", Dimension::Volume, 1),
    ("ml", Dimension::Volume, 1),
    ("st", Dimension::Count, 1),
];

/// An amount in a dimension's base unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Quantity {
    dimension: Dimension,
    amount: u64,
}

/// Why a quantity could not be parsed or combined.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QuantityError {
    #[error("{0:?} is not an amount followed by a unit, such as \"1,5 l\" or \"500 g\"")]
    Malformed(String),
    #[error("unknown unit {0:?}; known units are kg, hg, g, l, dl, cl, msk, tsk, krm, ml and st")]
    UnknownUnit(String),
    #[error("{0:?} is nothing; give an amount above zero")]
    Zero(String),
    #[error("{0:?} is finer than the smallest unit (1 g, 1 ml or 1 st)")]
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
}

impl Quantity {
    /// A quantity of `amount` base units of `dimension`.
    #[must_use]
    pub fn new(dimension: Dimension, amount: u64) -> Self {
        Quantity { dimension, amount }
    }

    #[must_use]
    pub fn dimension(self) -> Dimension {
        self.dimension
    }

    /// The amount in the dimension's base unit.
    #[must_use]
    pub fn amount(self) -> u64 {
        self.amount
    }

    #[must_use]
    pub fn is_zero(self) -> bool {
        self.amount == 0
    }

    /// What is left after taking `taken` from `self`.
    ///
    /// # Errors
    /// [`QuantityError::DimensionMismatch`] when the dimensions differ, and
    /// [`QuantityError::NotEnough`] when `taken` is larger than `self`.
    pub fn checked_sub(self, taken: Quantity) -> Result<Quantity, QuantityError> {
        if self.dimension != taken.dimension {
            return Err(QuantityError::DimensionMismatch {
                left: self,
                right: taken,
                left_dimension: self.dimension,
                right_dimension: taken.dimension,
            });
        }
        let amount = self
            .amount
            .checked_sub(taken.amount)
            .ok_or(QuantityError::NotEnough {
                available: self,
                wanted: taken,
            })?;
        Ok(Quantity::new(self.dimension, amount))
    }
}

impl FromStr for Quantity {
    type Err = QuantityError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let malformed = || QuantityError::Malformed(text.to_owned());
        let trimmed = text.trim();
        let split = trimmed
            .find(|c: char| !(c.is_ascii_digit() || c == ',' || c == '.'))
            .ok_or_else(malformed)?;
        let (number, unit) = trimmed.split_at(split);
        let unit = unit.trim().to_lowercase();
        let &(_, dimension, factor) = UNITS
            .iter()
            .find(|(name, _, _)| *name == unit)
            .ok_or_else(|| QuantityError::UnknownUnit(unit.clone()))?;

        let (whole, fraction) = match number.split_once([',', '.']) {
            Some((whole, fraction)) => (whole, fraction),
            None => (number, ""),
        };
        if whole.is_empty() || fraction.contains([',', '.']) {
            return Err(malformed());
        }
        let whole: u64 = whole.parse().map_err(|_| malformed())?;
        let mut amount = whole.checked_mul(factor).ok_or_else(malformed)?;
        let mut scale = factor;
        for digit in fraction.chars() {
            let digit = u64::from(digit.to_digit(10).ok_or_else(malformed)?);
            if !scale.is_multiple_of(10) {
                if digit == 0 {
                    continue;
                }
                return Err(QuantityError::TooPrecise(text.to_owned()));
            }
            scale /= 10;
            amount = amount.checked_add(digit * scale).ok_or_else(malformed)?;
        }
        if amount == 0 {
            return Err(QuantityError::Zero(text.to_owned()));
        }
        Ok(Quantity::new(dimension, amount))
    }
}

impl fmt::Display for Quantity {
    /// Shows the largest unit that fits the amount with at most two decimals.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let units = self.dimension.display_units();
        let &(name, size) = units
            .iter()
            .find(|&&(_, size)| {
                self.amount >= size && self.amount.is_multiple_of(size.div_ceil(100))
            })
            .unwrap_or(&units[units.len() - 1]);
        let whole = self.amount / size;
        let hundredths = (self.amount % size) * 100 / size;
        if hundredths == 0 {
            write!(f, "{whole} {name}")
        } else {
            let decimals = format!("{hundredths:02}");
            write!(f, "{whole},{} {name}", decimals.trim_end_matches('0'))
        }
    }
}
