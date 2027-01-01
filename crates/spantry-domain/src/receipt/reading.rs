use std::future::Future;
use std::num::NonZeroU32;

use chrono::NaiveDateTime;

use super::ore::Ore;
use super::photo::Photo;
use crate::expiry::Location;
use crate::inventory::{Category, ProductName};
use crate::quantity::Quantity;

/// What a reader made of a receipt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    pub shop: Option<String>,
    /// The time printed on the receipt, in the shop's local time.
    pub bought_at: Option<NaiveDateTime>,
    pub total: Ore,
    /// Everything that was paid for: goods, deposits, and discounts that do
    /// not belong to one item.
    pub lines: Vec<ReadLine>,
}

impl Reading {
    /// Whether the lines sum to the printed total, which a misread price or
    /// a missed line almost never does.
    #[must_use]
    pub fn adds_up(&self) -> bool {
        self.lines.iter().map(|line| line.price).sum::<Ore>() == self.total
    }
}

/// One line of a receipt, with the discounts of that item taken off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadLine {
    pub printed: String,
    pub price: Ore,
    /// What food it is, or `None` for a bag, a deposit or a discount.
    pub food: Option<Food>,
}

/// The reader's idea of what food a line is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Food {
    pub product: ProductName,
    pub category: Option<Category>,
    /// How many packs or pieces were bought; one for goods sold by weight.
    pub count: NonZeroU32,
    /// What one of them holds, or `None` when the receipt does not say.
    pub pack: Option<Quantity>,
    pub location: Option<Location>,
}

/// The names a reader should use when they fit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vocabulary {
    pub products: Vec<(ProductName, Category)>,
    pub categories: Vec<Category>,
}

/// How much effort a reading is worth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Care {
    /// Cheap, and right for most receipts.
    Quick,
    /// For a receipt that a quick reading got wrong.
    Thorough,
}

/// Why a photo could not be read.
#[derive(Debug, thiserror::Error)]
pub enum ReaderError {
    #[error("no receipt reader is set up")]
    NotSetUp,
    #[error("the receipt reader could not be reached or refused the request: {0}")]
    Unavailable(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("the receipt reader gave no usable answer: {0}")]
    Unusable(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// Reads photos of receipts.
pub trait ReceiptReader {
    /// # Errors
    /// [`ReaderError`].
    fn read(
        &self,
        photo: &Photo,
        vocabulary: &Vocabulary,
        care: Care,
    ) -> impl Future<Output = Result<Reading, ReaderError>> + Send;
}

/// Without a reader every photo is refused, and the rest of Spantry works.
impl<R: ReceiptReader + Sync> ReceiptReader for Option<R> {
    async fn read(
        &self,
        photo: &Photo,
        vocabulary: &Vocabulary,
        care: Care,
    ) -> Result<Reading, ReaderError> {
        match self {
            Some(reader) => reader.read(photo, vocabulary, care).await,
            None => Err(ReaderError::NotSetUp),
        }
    }
}
