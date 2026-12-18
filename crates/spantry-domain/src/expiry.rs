//! When an item stops being good to eat.
//!
//! Expiry is derived from where an item is stored, whether it has been
//! opened, the printed best-before date, and the shelf life of the item's
//! category in that place and state.

use std::fmt;
use std::str::FromStr;

use chrono::{Days, NaiveDate};

/// Where food is kept; the fridge when nothing else is said.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Location {
    #[default]
    Fridge,
    Freezer,
    Pantry,
}

impl Location {
    /// All locations, in display order.
    pub const ALL: [Location; 3] = [Location::Fridge, Location::Freezer, Location::Pantry];

    /// The stable name used in storage and on the command line.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Location::Fridge => "fridge",
            Location::Freezer => "freezer",
            Location::Pantry => "pantry",
        }
    }
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A location name that is not one of the known places.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown location {0:?}; use fridge (kyl), freezer (frys) or pantry (skafferi)")]
pub struct UnknownLocation(pub String);

impl FromStr for Location {
    type Err = UnknownLocation;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.trim().to_lowercase().as_str() {
            "fridge" | "kyl" | "kylskåp" => Ok(Location::Fridge),
            "freezer" | "frys" => Ok(Location::Freezer),
            "pantry" | "skafferi" | "skåp" => Ok(Location::Pantry),
            _ => Err(UnknownLocation(text.to_owned())),
        }
    }
}

/// The facts about one stored item that decide its expiry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageFacts {
    pub location: Location,
    pub printed_best_before: Option<NaiveDate>,
    pub opened_on: Option<NaiveDate>,
    /// When the item was put in its current location.
    pub stored_on: NaiveDate,
}

impl StorageFacts {
    #[must_use]
    pub fn is_opened(&self) -> bool {
        self.opened_on.is_some()
    }
}

/// A category's shelf lives in one location, in days.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShelfLifeDays {
    pub unopened: Option<u32>,
    pub opened: Option<u32>,
}

/// Why no expiry date could be worked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ExpiryError {
    #[error("no shelf life is known for this category in this location when {}", if *.opened { "opened" } else { "unopened" })]
    MissingShelfLife { opened: bool },
    #[error("the shelf life reaches past the last representable date")]
    OutOfRange,
}

/// The date `facts` describes an item as expiring on.
///
/// `shelf_life` holds the category's shelf lives in the item's location. The
/// rules:
/// - In the freezer, the shelf life for the item's state counts from the day
///   it was frozen; the printed date no longer applies.
/// - Unopened, the printed date when there is one, otherwise the unopened
///   shelf life counted from the day the item was stored.
/// - Opened, the opened shelf life counted from the opening day, but never
///   later than the item would have lasted unopened: the printed date, or
///   without one, the unopened shelf life from the day it was stored.
///
/// # Errors
/// [`ExpiryError::MissingShelfLife`] when the rule needs a shelf life that is
/// `None`, and [`ExpiryError::OutOfRange`] when the date would overflow.
pub fn expires_on(
    facts: &StorageFacts,
    shelf_life: ShelfLifeDays,
) -> Result<NaiveDate, ExpiryError> {
    let after = |start: NaiveDate, opened: bool| {
        let days = if opened {
            shelf_life.opened
        } else {
            shelf_life.unopened
        };
        let days = days.ok_or(ExpiryError::MissingShelfLife { opened })?;
        start
            .checked_add_days(Days::new(u64::from(days)))
            .ok_or(ExpiryError::OutOfRange)
    };
    if facts.location == Location::Freezer {
        return after(facts.stored_on, facts.is_opened());
    }
    let unopened_until = match facts.printed_best_before {
        Some(printed) => printed,
        None => after(facts.stored_on, false)?,
    };
    match facts.opened_on {
        None => Ok(unopened_until),
        Some(opened) => Ok(after(opened, true)?.min(unopened_until)),
    }
}
