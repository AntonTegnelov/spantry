//! When an item stops being good to eat.
//!
//! Expiry is derived from where an item is stored, whether it has been
//! opened, the printed best-before date, and the shelf life of the item's
//! category in that place and state.

use std::fmt;
use std::str::FromStr;

use chrono::{Days, NaiveDate};

/// Where food is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Location {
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

/// Why no expiry date could be worked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ExpiryError {
    #[error("no shelf life is known for this category in this location and state")]
    MissingShelfLife,
}

/// The date `facts` describes an item as expiring on.
///
/// `shelf_life_days` is the category's shelf life for the item's location and
/// opened state. The rules:
/// - In the freezer, the shelf life counts from the day the item was frozen;
///   the printed date no longer applies.
/// - Unopened, the printed date when there is one, otherwise the shelf life
///   counted from the day the item was stored.
/// - Opened, the shelf life counted from the opening day, but never later than
///   the printed date.
///
/// # Errors
/// [`ExpiryError::MissingShelfLife`] when the rule needs a shelf life and
/// `shelf_life_days` is `None`.
pub fn expires_on(
    facts: &StorageFacts,
    shelf_life_days: Option<u32>,
) -> Result<NaiveDate, ExpiryError> {
    let after = |start: NaiveDate| {
        let days = shelf_life_days.ok_or(ExpiryError::MissingShelfLife)?;
        Ok(start + Days::new(u64::from(days)))
    };
    if facts.location == Location::Freezer {
        return after(facts.stored_on);
    }
    match (facts.opened_on, facts.printed_best_before) {
        (None, Some(printed)) => Ok(printed),
        (None, None) => after(facts.stored_on),
        (Some(opened), printed) => {
            let by_shelf_life = after(opened)?;
            Ok(printed.map_or(by_shelf_life, |printed| printed.min(by_shelf_life)))
        }
    }
}
