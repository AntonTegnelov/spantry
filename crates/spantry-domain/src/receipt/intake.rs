use std::num::NonZeroU32;

use super::photo::Photo;
use super::reading::{Care, ReadLine, ReaderError, Reading, ReceiptReader, Vocabulary};
use super::record::{
    Entry, Line, LineId, LineState, Meaning, NewReceipt, Printed, Receipt, ReceiptId, ReceiptStore,
};
use crate::expiry::Location;
use crate::inventory::{
    AddItem, Category, Clock, EmptyName, Inventory, InventoryError, Item, ProductName, Store,
    StoreError,
};
use crate::quantity::Quantity;

/// Why a receipt or an answer about a line was refused.
#[derive(Debug, thiserror::Error)]
pub enum ReceiptError {
    #[error("there is nothing bought on the photo; is it a receipt?")]
    NothingBought,
    #[error("no receipt with id {0}")]
    ReceiptNotFound(ReceiptId),
    #[error("no receipt line with id {0}")]
    LineNotFound(LineId),
    #[error("line {0} is already in the inventory")]
    AlreadyStocked(LineId),
    #[error("say which product line {0} is")]
    ProductNeeded(LineId),
    #[error("say how much was bought on line {0}")]
    QuantityNeeded(LineId),
    #[error("a line of the receipt was read without its text")]
    BlankLine(#[from] EmptyName),
    #[error(transparent)]
    Reader(#[from] ReaderError),
    #[error(transparent)]
    Inventory(#[from] InventoryError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The owner's answer about a line. What is left out is taken from the
/// line's suggestion.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    pub product: Option<ProductName>,
    pub category: Option<Category>,
    pub quantity: Option<Quantity>,
    pub location: Option<Location>,
}

/// Lends a store for one step at a time, so that nothing holds it while a
/// photo is being read.
pub trait Lender {
    type Store: Store + ReceiptStore;

    fn lend<T>(&self, work: impl FnOnce(&Self::Store) -> T) -> T;
}

/// A receipt that was sent in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakenIn {
    pub receipt: Receipt,
    /// Whether it was sent in before, so that nothing changed now.
    pub known: bool,
}

/// Reads a photo and takes what was bought into the inventory.
///
/// The quick reading is checked against the printed total, and a receipt
/// that does not add up is read again thoroughly. When it still does not,
/// every line of food waits for the owner.
///
/// A photo or a receipt that was taken in before changes nothing, so a
/// request that failed halfway can be sent again.
///
/// # Errors
/// [`ReceiptError::NothingBought`], a failure of the reader, or a store
/// failure. Nothing is stored then.
pub async fn take_in(
    lender: &impl Lender,
    clock: &impl Clock,
    reader: &impl ReceiptReader,
    photo: &Photo,
) -> Result<TakenIn, ReceiptError> {
    let earlier = lender.lend(|store| Receipts::new(store, clock).of_photo(photo))?;
    if let Some(receipt) = earlier {
        return Ok(TakenIn {
            receipt,
            known: true,
        });
    }
    let vocabulary = lender.lend(vocabulary)?;
    let mut reading = reader.read(photo, &vocabulary, Care::Quick).await?;
    if !reading.adds_up() {
        reading = reader.read(photo, &vocabulary, Care::Thorough).await?;
    }
    lender.lend(|store| Receipts::new(store, clock).file(photo, reading))
}

fn vocabulary(store: &impl Store) -> Result<Vocabulary, StoreError> {
    let mut categories: Vec<Category> = store
        .shelf_lives()?
        .into_iter()
        .map(|row| row.category)
        .collect();
    categories.dedup();
    Ok(Vocabulary {
        products: store.products()?,
        categories,
    })
}

/// The operations on receipts that were taken in.
pub struct Receipts<S, C> {
    store: S,
    clock: C,
}

impl<S: Store + ReceiptStore, C: Clock> Receipts<S, C> {
    pub fn new(store: S, clock: C) -> Self {
        Receipts { store, clock }
    }

    /// # Errors
    /// [`ReceiptError::ReceiptNotFound`] or a store failure.
    pub fn receipt(&self, id: ReceiptId) -> Result<Receipt, ReceiptError> {
        self.store
            .receipt(id)?
            .ok_or(ReceiptError::ReceiptNotFound(id))
    }

    /// The lines that wait for the owner, oldest first.
    ///
    /// # Errors
    /// A store failure.
    pub fn waiting(&self) -> Result<Vec<Line>, ReceiptError> {
        Ok(self.store.lines(LineState::Waiting)?)
    }

    /// Puts a line that waits, or was skipped, into the inventory, and
    /// remembers what its printed text means. Other lines that wait with the
    /// same text follow it when their receipt adds up and their amount is
    /// known. Returns the changed lines, the given one first.
    ///
    /// # Errors
    /// [`ReceiptError::AlreadyStocked`], [`ReceiptError::ProductNeeded`] or
    /// [`ReceiptError::QuantityNeeded`] when neither the answer nor the
    /// suggestion says, or what [`Inventory::add`] refuses.
    pub fn accept(&self, id: LineId, answer: Answer) -> Result<Vec<Line>, ReceiptError> {
        self.store.atomically(|| {
            let mut line = self.open_line(id)?;
            let product = answer
                .product
                .or_else(|| line.entry.product.clone())
                .ok_or(ReceiptError::ProductNeeded(id))?;
            // The suggested category belongs to the suggested product, and
            // gives way to the one the product is already stored under.
            let suggested = match self.store.product_category(&product)? {
                None if line.entry.product.as_ref() == Some(&product) => {
                    line.entry.category.clone()
                }
                _ => None,
            };
            let stored = self.add(AddItem {
                product: product.clone(),
                category: answer.category.or(suggested),
                quantity: answer
                    .quantity
                    .or(line.entry.quantity)
                    .ok_or(ReceiptError::QuantityNeeded(id))?,
                location: answer.location.or(line.entry.location).unwrap_or_default(),
                printed_best_before: None,
            })?;
            line.entry = Entry {
                state: LineState::Stocked,
                product: Some(stored.product),
                category: Some(stored.category),
                quantity: Some(stored.quantity),
                location: Some(stored.facts.location),
                ..line.entry
            };
            self.store.update_line(&line)?;
            let meaning = Meaning::Product {
                pack: match answer.quantity {
                    Some(quantity) => pack_of(quantity, line.entry.count),
                    None => self.remembered_pack(&line.entry.printed, &product)?,
                },
                product,
                location: stored.facts.location,
            };
            self.store.set_meaning(&line.entry.printed, &meaning)?;
            self.settle_others(line)
        })
    }

    /// Leaves a line out of the inventory, and remembers to do so with the
    /// same printed text. Other lines that wait with that text follow it.
    /// Returns the changed lines, the given one first.
    ///
    /// # Errors
    /// [`ReceiptError::LineNotFound`], [`ReceiptError::AlreadyStocked`] or a
    /// store failure.
    pub fn skip(&self, id: LineId) -> Result<Vec<Line>, ReceiptError> {
        self.store.atomically(|| {
            let mut line = self.open_line(id)?;
            line.entry.state = LineState::Skipped;
            self.store.update_line(&line)?;
            self.store
                .set_meaning(&line.entry.printed, &Meaning::Nothing)?;
            self.settle_others(line)
        })
    }

    fn open_line(&self, id: LineId) -> Result<Line, ReceiptError> {
        let line = self.store.line(id)?.ok_or(ReceiptError::LineNotFound(id))?;
        if line.entry.state == LineState::Stocked {
            return Err(ReceiptError::AlreadyStocked(id));
        }
        Ok(line)
    }

    fn add(&self, item: AddItem) -> Result<Item, InventoryError> {
        let inventory = Inventory::new(&self.store, &self.clock);
        Ok(inventory.add(item)?.item)
    }

    fn remembered_pack(
        &self,
        printed: &Printed,
        product: &ProductName,
    ) -> Result<Option<Quantity>, StoreError> {
        Ok(match self.store.meaning(printed)? {
            Some(Meaning::Product {
                product: remembered,
                pack,
                ..
            }) if remembered == *product => pack,
            _ => None,
        })
    }

    /// Applies what was just learned from `answered` to the lines that wait
    /// with the same text.
    fn settle_others(&self, answered: Line) -> Result<Vec<Line>, ReceiptError> {
        let waiting = self.store.lines(LineState::Waiting)?;
        let mut changed = vec![answered];
        for mut line in waiting {
            if line.entry.printed != changed[0].entry.printed {
                continue;
            }
            let trusted = self.receipt(line.receipt)?.adds_up;
            line.entry = self.settle(line.entry, trusted)?;
            self.store.update_line(&line)?;
            if line.entry.state != LineState::Waiting {
                changed.push(line);
            }
        }
        Ok(changed)
    }

    fn of_photo(&self, photo: &Photo) -> Result<Option<Receipt>, ReceiptError> {
        let id = self.store.receipt_of(&photo.hash())?;
        id.map(|id| self.receipt(id)).transpose()
    }

    /// Stores a reading with what became of each line, unless the receipt is
    /// already there.
    fn file(&self, photo: &Photo, reading: Reading) -> Result<TakenIn, ReceiptError> {
        if reading.lines.is_empty() {
            return Err(ReceiptError::NothingBought);
        }
        self.store.atomically(|| {
            let same_photo = self.store.receipt_of(&photo.hash())?;
            let same_receipt = match reading.bought_at {
                Some(bought_at) => self.store.receipt_from(bought_at, reading.total)?,
                None => None,
            };
            if let Some(id) = same_photo.or(same_receipt) {
                return Ok(TakenIn {
                    receipt: self.receipt(id)?,
                    known: true,
                });
            }
            let adds_up = reading.adds_up();
            let entries = reading
                .lines
                .into_iter()
                .map(|line| self.settle(entry(line)?, adds_up))
                .collect::<Result<Vec<_>, _>>()?;
            let id = self.store.insert_receipt(&NewReceipt {
                photo: photo.hash(),
                shop: reading.shop,
                bought_at: reading.bought_at,
                total: reading.total,
                adds_up,
                entries,
            })?;
            Ok(TakenIn {
                receipt: self.receipt(id)?,
                known: false,
            })
        })
    }

    /// Decides what becomes of a line from what is remembered about its
    /// text, and stocks it when the product is known and the receipt can be
    /// trusted.
    fn settle(&self, mut entry: Entry, trusted: bool) -> Result<Entry, ReceiptError> {
        match self.store.meaning(&entry.printed)? {
            Some(Meaning::Nothing) => {
                entry.state = LineState::Skipped;
                return Ok(entry);
            }
            Some(Meaning::Product {
                product,
                location,
                pack,
            }) => {
                entry.state = LineState::Waiting;
                entry.product = Some(product);
                entry.location = Some(location);
                entry.quantity = known_amount(entry.quantity, pack, entry.count);
            }
            None => {}
        }
        let Some(product) = entry.product.clone() else {
            return Ok(entry);
        };
        let Some(category) = self.store.product_category(&product)? else {
            return Ok(entry);
        };
        entry.category = Some(category);
        let (true, Some(quantity)) = (trusted, entry.quantity) else {
            return Ok(entry);
        };
        let added = self.add(AddItem {
            product,
            category: None,
            quantity,
            location: entry.location.unwrap_or_default(),
            printed_best_before: None,
        });
        match added {
            Ok(item) => {
                entry.state = LineState::Stocked;
                entry.location = Some(item.facts.location);
                Ok(entry)
            }
            // The category does not keep where the reader would put it.
            Err(InventoryError::MissingShelfLife { .. }) => Ok(entry),
            Err(other) => Err(other.into()),
        }
    }
}

/// A line as it was read: food waits, and anything else is skipped.
fn entry(line: ReadLine) -> Result<Entry, EmptyName> {
    let printed = Printed::new(&line.printed)?;
    Ok(match line.food {
        Some(food) => Entry {
            printed,
            price: line.price,
            state: LineState::Waiting,
            product: Some(food.product),
            category: food.category,
            count: food.count,
            quantity: food.pack.and_then(|pack| times(pack, food.count)),
            location: food.location,
        },
        None => Entry {
            printed,
            price: line.price,
            state: LineState::Skipped,
            product: None,
            category: None,
            count: NonZeroU32::MIN,
            quantity: None,
            location: None,
        },
    })
}

/// The amount read from a receipt, unless the owner has said what a pack
/// holds and the receipt does not state that kind of amount.
fn known_amount(
    read: Option<Quantity>,
    pack: Option<Quantity>,
    count: NonZeroU32,
) -> Option<Quantity> {
    match (read, pack) {
        (Some(read), Some(pack)) if read.dimension() == pack.dimension() => Some(read),
        (read, Some(pack)) => times(pack, count).or(read),
        (read, None) => read,
    }
}

fn times(pack: Quantity, count: NonZeroU32) -> Option<Quantity> {
    let thousandths = pack.thousandths().checked_mul(u64::from(count.get()))?;
    Some(Quantity::from_thousandths(pack.dimension(), thousandths))
}

/// What each of `count` packs holds, when they divide `total` evenly.
fn pack_of(total: Quantity, count: NonZeroU32) -> Option<Quantity> {
    let count = u64::from(count.get());
    let thousandths = total.thousandths();
    thousandths
        .is_multiple_of(count)
        .then(|| Quantity::from_thousandths(total.dimension(), thousandths / count))
}
