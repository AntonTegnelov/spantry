//! Per-product equivalences between mass, volume and count, such as one egg
//! weighing 60 g or a decilitre of flour weighing 60 g.

use crate::quantity::{Dimension, Quantity, QuantityError};

/// States that `from` of a product is as much as `to` of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Conversion {
    from: Quantity,
    to: Quantity,
}

/// Why a conversion could not be made or applied.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConversionError {
    #[error("a conversion links two different kinds of amount, but both are {0:?}")]
    SameDimension(Dimension),
    #[error("a conversion cannot involve an amount of zero")]
    Zero,
    #[error("no conversion is known from {from:?} to {to:?}")]
    Missing { from: Dimension, to: Dimension },
    #[error(transparent)]
    Quantity(#[from] QuantityError),
}

impl Conversion {
    /// # Errors
    /// [`ConversionError::SameDimension`] when `from` and `to` measure the
    /// same thing, and [`ConversionError::Zero`] when either is zero.
    pub fn new(from: Quantity, to: Quantity) -> Result<Self, ConversionError> {
        if from.is_zero() || to.is_zero() {
            return Err(ConversionError::Zero);
        }
        if from.dimension() == to.dimension() {
            return Err(ConversionError::SameDimension(from.dimension()));
        }
        Ok(Conversion { from, to })
    }

    #[must_use]
    pub fn from(self) -> Quantity {
        self.from
    }

    #[must_use]
    pub fn to(self) -> Quantity {
        self.to
    }
}

/// `quantity` expressed in `dimension`, using one of a product's `conversions`
/// in either direction.
///
/// # Errors
/// [`ConversionError::Missing`] when no conversion links the two dimensions.
pub fn convert(
    quantity: Quantity,
    dimension: Dimension,
    conversions: &[Conversion],
) -> Result<Quantity, ConversionError> {
    if quantity.dimension() == dimension {
        return Ok(quantity);
    }
    let (from, to) = conversions
        .iter()
        .find_map(|c| {
            if c.from.dimension() == quantity.dimension() && c.to.dimension() == dimension {
                Some((c.from, c.to))
            } else if c.to.dimension() == quantity.dimension() && c.from.dimension() == dimension {
                Some((c.to, c.from))
            } else {
                None
            }
        })
        .ok_or(ConversionError::Missing {
            from: quantity.dimension(),
            to: dimension,
        })?;
    Ok(quantity.scaled(to.thousandths(), from.thousandths(), dimension)?)
}
