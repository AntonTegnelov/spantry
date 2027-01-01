use std::fmt;
use std::num::NonZeroU32;

use chrono::NaiveDateTime;

use super::ore::Ore;
use super::photo::PhotoHash;
use crate::expiry::Location;
use crate::inventory::{Category, EmptyName, ProductName, StoreError, normalise};
use crate::quantity::Quantity;

/// Identifies a receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReceiptId(pub i64);

/// Identifies a line, among the lines of every receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineId(pub i64);

impl fmt::Display for ReceiptId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl fmt::Display for LineId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The text a shop prints for an item, lower-cased and with single spaces,
/// so that it is the same on every receipt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Printed(String);

impl Printed {
    /// # Errors
    /// [`EmptyName`] when `text` is blank.
    pub fn new(text: &str) -> Result<Self, EmptyName> {
        normalise(&text.split_whitespace().collect::<Vec<_>>().join(" ")).map(Printed)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Printed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What the owner has said a printed text means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Meaning {
    Product {
        product: ProductName,
        location: Location,
        /// What one pack holds, for a shop that does not print it.
        pack: Option<Quantity>,
    },
    /// Nothing to keep in the inventory.
    Nothing,
}

/// What has become of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineState {
    /// It is in the inventory.
    Stocked,
    /// The owner has to say what it is.
    Waiting,
    /// It is not food, or the owner does not want it in the inventory.
    Skipped,
}

impl LineState {
    /// The stable name used in storage and by every surface.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            LineState::Stocked => "stocked",
            LineState::Waiting => "waiting",
            LineState::Skipped => "skipped",
        }
    }

    /// The state with this name, if there is one.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        [LineState::Stocked, LineState::Waiting, LineState::Skipped]
            .into_iter()
            .find(|state| state.name() == name)
    }
}

/// What is known about a line: what was stored once it is stocked, and a
/// suggestion before that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub printed: Printed,
    pub price: Ore,
    pub state: LineState,
    pub product: Option<ProductName>,
    pub category: Option<Category>,
    /// How many packs or pieces were bought.
    pub count: NonZeroU32,
    /// What they hold together.
    pub quantity: Option<Quantity>,
    pub location: Option<Location>,
}

/// A line of a stored receipt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub id: LineId,
    pub receipt: ReceiptId,
    pub entry: Entry,
}

/// A receipt as it is about to be stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewReceipt {
    pub photo: PhotoHash,
    pub shop: Option<String>,
    pub bought_at: Option<NaiveDateTime>,
    pub total: Ore,
    /// Whether the lines sum to the total. When they do not, something was
    /// misread, and every line of food waits for the owner.
    pub adds_up: bool,
    pub entries: Vec<Entry>,
}

/// A stored receipt with its lines in printed order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Receipt {
    pub id: ReceiptId,
    pub shop: Option<String>,
    pub bought_at: Option<NaiveDateTime>,
    pub total: Ore,
    pub adds_up: bool,
    pub lines: Vec<Line>,
}

/// Where receipts and the meanings of printed texts are kept.
pub trait ReceiptStore {
    /// # Errors
    /// [`StoreError`] when the store cannot be written.
    fn insert_receipt(&self, receipt: &NewReceipt) -> Result<ReceiptId, StoreError>;

    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn receipt(&self, id: ReceiptId) -> Result<Option<Receipt>, StoreError>;

    /// The receipt that was read from this very photo.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn receipt_of(&self, photo: &PhotoHash) -> Result<Option<ReceiptId>, StoreError>;

    /// A receipt printed at this time with this total.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn receipt_from(
        &self,
        bought_at: NaiveDateTime,
        total: Ore,
    ) -> Result<Option<ReceiptId>, StoreError>;

    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn line(&self, id: LineId) -> Result<Option<Line>, StoreError>;

    /// Every line in the given state, oldest first.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn lines(&self, state: LineState) -> Result<Vec<Line>, StoreError>;

    /// Replaces the stored line with the same id.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be written.
    fn update_line(&self, line: &Line) -> Result<(), StoreError>;

    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn meaning(&self, printed: &Printed) -> Result<Option<Meaning>, StoreError>;

    /// Adds or replaces what a printed text means.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be written.
    fn set_meaning(&self, printed: &Printed, meaning: &Meaning) -> Result<(), StoreError>;
}

impl<T: ReceiptStore + ?Sized> ReceiptStore for &T {
    fn insert_receipt(&self, receipt: &NewReceipt) -> Result<ReceiptId, StoreError> {
        (**self).insert_receipt(receipt)
    }
    fn receipt(&self, id: ReceiptId) -> Result<Option<Receipt>, StoreError> {
        (**self).receipt(id)
    }
    fn receipt_of(&self, photo: &PhotoHash) -> Result<Option<ReceiptId>, StoreError> {
        (**self).receipt_of(photo)
    }
    fn receipt_from(
        &self,
        bought_at: NaiveDateTime,
        total: Ore,
    ) -> Result<Option<ReceiptId>, StoreError> {
        (**self).receipt_from(bought_at, total)
    }
    fn line(&self, id: LineId) -> Result<Option<Line>, StoreError> {
        (**self).line(id)
    }
    fn lines(&self, state: LineState) -> Result<Vec<Line>, StoreError> {
        (**self).lines(state)
    }
    fn update_line(&self, line: &Line) -> Result<(), StoreError> {
        (**self).update_line(line)
    }
    fn meaning(&self, printed: &Printed) -> Result<Option<Meaning>, StoreError> {
        (**self).meaning(printed)
    }
    fn set_meaning(&self, printed: &Printed, meaning: &Meaning) -> Result<(), StoreError> {
        (**self).set_meaning(printed, meaning)
    }
}
