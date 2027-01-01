//! The form Claude answers in, and its translation to the domain.

use std::num::NonZeroU32;

use chrono::NaiveDateTime;
use schemars::JsonSchema;
use serde::Deserialize;
use spantry_domain::expiry::Location;
use spantry_domain::inventory::{Category, EmptyName, ProductName};
use spantry_domain::quantity::Quantity;
use spantry_domain::receipt::{Food, OreError, ReadLine, Reading, Vocabulary};

#[derive(Deserialize, JsonSchema)]
pub struct Answer {
    shop: Option<String>,
    bought_at: Option<String>,
    total: String,
    lines: Vec<AnswerLine>,
}

#[derive(Deserialize, JsonSchema)]
struct AnswerLine {
    printed: String,
    price: String,
    food: Option<AnswerFood>,
}

#[derive(Deserialize, JsonSchema)]
struct AnswerFood {
    product: String,
    category: Option<String>,
    count: u32,
    pack: Option<String>,
    location: Option<AnswerLocation>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum AnswerLocation {
    Fridge,
    Freezer,
    Pantry,
}

/// Why an answer in the right form still makes no sense.
#[derive(Debug, thiserror::Error)]
pub enum AnswerError {
    #[error(transparent)]
    Price(#[from] OreError),
    #[error("a line has no text or no product name")]
    Name(#[from] EmptyName),
}

impl Answer {
    /// A detail that cannot be used is left out and logged, and the line then
    /// waits for the owner. A price cannot be left out.
    pub fn into_reading(self, vocabulary: &Vocabulary) -> Result<Reading, AnswerError> {
        Ok(Reading {
            shop: self.shop,
            bought_at: self.bought_at.and_then(|text| {
                usable(
                    "bought_at",
                    NaiveDateTime::parse_from_str(&text, "%Y-%m-%dT%H:%M"),
                )
            }),
            total: self.total.parse()?,
            lines: self
                .lines
                .into_iter()
                .map(|line| line.into_line(vocabulary))
                .collect::<Result<_, _>>()?,
        })
    }
}

impl AnswerLine {
    fn into_line(self, vocabulary: &Vocabulary) -> Result<ReadLine, AnswerError> {
        Ok(ReadLine {
            printed: self.printed,
            price: self.price.parse()?,
            food: self
                .food
                .map(|food| food.into_food(vocabulary))
                .transpose()?,
        })
    }
}

impl AnswerFood {
    fn into_food(self, vocabulary: &Vocabulary) -> Result<Food, EmptyName> {
        // Without a believable count, the amount is not known either.
        let count = usable("count", NonZeroU32::try_from(self.count));
        Ok(Food {
            product: ProductName::new(&self.product)?,
            category: self
                .category
                .and_then(|text| usable("category", Category::new(&text)))
                .filter(|category| vocabulary.categories.contains(category)),
            pack: count
                .and(self.pack)
                .and_then(|text| usable("pack", text.parse::<Quantity>())),
            count: count.unwrap_or(NonZeroU32::MIN),
            location: self.location.map(|location| match location {
                AnswerLocation::Fridge => Location::Fridge,
                AnswerLocation::Freezer => Location::Freezer,
                AnswerLocation::Pantry => Location::Pantry,
            }),
        })
    }
}

fn usable<T, E: std::fmt::Display>(field: &str, value: Result<T, E>) -> Option<T> {
    value
        .inspect_err(|error| tracing::warn!(field, %error, "left out an unusable detail"))
        .ok()
}
